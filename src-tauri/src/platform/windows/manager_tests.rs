//! Against windows that the tests open on this computer. They need a desktop, like the one in CI.

use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use ::windows::core::{w, HSTRING};
use ::windows::Win32::Foundation::LRESULT;
use ::windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, PostMessageW, PostQuitMessage,
    RegisterClassW, MSG, WM_APP, WM_CLOSE, WM_DESTROY, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_POPUP, WS_VISIBLE,
};

use super::*;
use crate::config::{Config, Owns, TimerConfig};
use crate::platform::windows::displays::WindowsDisplays;
use crate::platform::Displays;

/// They share one desktop, so only one test at a time.
static DESKTOP: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
const FREEZE: u32 = WM_APP;

extern "system" fn behave(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match message {
        FREEZE => thread::sleep(Duration::from_millis(wparam.0 as u64)),
        // SAFETY: the window receiving this is the one destroyed, on its own thread.
        WM_CLOSE => drop(unsafe { DestroyWindow(window) }),
        // SAFETY: it only ends the loop of this thread.
        WM_DESTROY => unsafe { PostQuitMessage(0) },
        // SAFETY: the same values that Windows sent.
        _ => return unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
    LRESULT(0)
}

/// A menu closes itself and nothing else: its thread belongs to the window that owns it.
extern "system" fn behave_as_menu(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message == WM_CLOSE {
        // SAFETY: the window receiving this is the one destroyed, on its own thread.
        drop(unsafe { DestroyWindow(window) });
        return LRESULT(0);
    }
    // SAFETY: the same values that Windows sent.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}

/// A window that this one owns.
#[derive(Clone, Copy, PartialEq)]
enum Owned {
    Nothing,
    /// Hidden, like the toolbar of Zoom.
    Toolbar,
    /// Visible and always on top, like the menu of a participant in Zoom.
    Menu,
}

/// A window with its own thread, like the one of another program.
struct TestWindow(WindowRef);

impl TestWindow {
    fn open(title: &str, topmost: bool) -> Self {
        Self::open_with(title, topmost, Owned::Nothing)
    }

    fn open_with(title: &str, topmost: bool, owned: Owned) -> Self {
        Self::open_at(title, topmost, owned, None)
    }

    /// Without borders and exactly on this area, like a full screen projector of OBS.
    fn open_projector(title: &str, area: Area) -> Self {
        Self::open_at(title, true, Owned::Nothing, Some(area))
    }

    fn open_at(title: &str, topmost: bool, owned: Owned, filling: Option<Area>) -> Self {
        let (send, receive) = mpsc::channel();
        let name = title.to_string();
        thread::spawn(move || {
            let _pixels = super::super::RealPixels::new();
            let class = w!("ControlAvTest");
            let style = if topmost { WS_EX_TOPMOST } else { WINDOW_EX_STYLE(0) };
            // SAFETY: the class stays registered, and `behave` lives as long as the program. The
            // second time registering fails, which is fine.
            unsafe {
                RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(behave), lpszClassName: class, ..Default::default() });
                let (frame, place) = match filling {
                    Some(area) => (WS_POPUP, area),
                    None => (WS_OVERLAPPEDWINDOW, Area { x: 100, y: 100, width: 700, height: 500 }),
                };
                let window = CreateWindowExW(
                    style,
                    class,
                    &HSTRING::from(name),
                    frame | WS_VISIBLE,
                    place.x,
                    place.y,
                    place.width,
                    place.height,
                    None,
                    None,
                    None,
                    None,
                );
                if let (Owned::Toolbar, Ok(owner)) = (owned, &window) {
                    let class = w!("ControlAvToolbar");
                    RegisterClassW(&WNDCLASSW {
                        lpfnWndProc: Some(behave),
                        lpszClassName: class,
                        ..Default::default()
                    });
                    let none = WINDOW_EX_STYLE(0);
                    CreateWindowExW(none, class, None, WS_POPUP, 0, 0, 0, 0, Some(*owner), None, None, None).unwrap();
                }
                if let (Owned::Menu, Ok(owner)) = (owned, &window) {
                    let class = w!("ControlAvMenu");
                    RegisterClassW(&WNDCLASSW {
                        lpfnWndProc: Some(behave_as_menu),
                        lpszClassName: class,
                        ..Default::default()
                    });
                    let style = WS_POPUP | WS_VISIBLE;
                    CreateWindowExW(
                        WS_EX_TOPMOST,
                        class,
                        None,
                        style,
                        200,
                        200,
                        250,
                        300,
                        Some(*owner),
                        None,
                        None,
                        None,
                    )
                    .unwrap();
                }
                send.send(window.map(id)).unwrap();
                let mut message = MSG::default();
                while GetMessageW(&mut message, None, 0, 0).as_bool() {
                    DispatchMessageW(&message);
                }
            }
        });
        let id = receive.recv().unwrap().expect("these tests need a desktop");
        let window = Self(WindowRef { id, title: title.into() });
        // Until the animation of opening ends, Windows may still move it.
        thread::sleep(Duration::from_millis(400));
        window
    }

    fn freeze(&self, time: Duration) {
        // SAFETY: the window only receives a number.
        unsafe { PostMessageW(Some(handle(self.0.id)), FREEZE, WPARAM(time.as_millis() as usize), LPARAM(0)) }.unwrap();
        thread::sleep(Duration::from_millis(100));
    }

    fn read(&self) -> OpenWindow {
        read_desk(0).unwrap().window(&self.0).unwrap().clone()
    }
}

impl Drop for TestWindow {
    fn drop(&mut self) {
        // SAFETY: the window only receives a message.
        let _ = unsafe { PostMessageW(Some(handle(self.0.id)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        thread::sleep(Duration::from_millis(100));
    }
}

/// The windows belong to this same process, so here they must count.
fn manager() -> WindowsManager {
    WindowsManager { own_process: 0, ..Default::default() }
}

fn no_timer() -> TimerGuard {
    let timer = TimerConfig { absent: true, ..Default::default() };
    TimerGuard::new(&Config { timer, ..Default::default() }, true).unwrap()
}

async fn screen() -> Display {
    WindowsDisplays.list().await.unwrap().into_iter().find(|display| display.primary).unwrap()
}

/// The app also gives a window a moment to show the change. See `act_and_verify`.
async fn soon(what: impl AsyncFn() -> bool) -> bool {
    for _ in 0..20 {
        if what().await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    false
}

async fn is_seen(manager: &WindowsManager, window: &TestWindow, display: &Display) -> bool {
    soon(async || manager.topmost_on(display).await.unwrap().as_ref() == Some(&window.0)).await
}

async fn is_at(manager: &WindowsManager, window: &TestWindow, place: &Placement) -> bool {
    soon(async || manager.placement(&window.0).await.unwrap().matches(place)).await
}

#[tokio::test]
async fn a_window_is_found_with_all_its_details() {
    let _desktop = DESKTOP.lock().await;
    let window = TestWindow::open("Control AV prueba única", false);
    let manager = manager();
    let choices = manager.list().await.unwrap();
    let choice = choices.iter().find(|choice| choice.pattern.title == window.0.title).unwrap();
    assert_eq!(choice.pattern.class_name, "ControlAvTest");
    let program = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
    assert_eq!(choice.pattern.process, program);
    assert!(!choice.always_on_top && choice.display.is_some());
    assert_eq!(manager.find(&choice.pattern).await.unwrap().unwrap(), window.0);

    let open = window.read();
    println!("{open:#?}");
    assert_eq!(open.frame, Area { x: 100, y: 100, width: 700, height: 500 });
    assert_eq!(open.normal, open.frame);

    let mine = WindowsManager::default();
    assert_eq!(mine.find(&choice.pattern).await.unwrap(), None, "the app never chooses its own windows");
}

#[tokio::test]
async fn the_second_of_two_equal_windows_is_renamed() {
    let _desktop = DESKTOP.lock().await;
    let title = "Reunión de prueba";
    let (main, second) = (TestWindow::open_with(title, false, Owned::Toolbar), TestWindow::open(title, false));
    let manager = manager();
    let pattern = |expected| WindowPattern {
        class_name: "ControlAvTest".into(),
        owns: Some(Owns { class_name: "ControlAvToolbar".into(), expected }),
        ..Default::default()
    };
    assert_eq!(manager.find(&pattern(true)).await.unwrap().unwrap(), main.0);
    assert_eq!(manager.find(&pattern(false)).await.unwrap().unwrap(), second.0);

    let before = second.read();
    let new = "Reunión de prueba - Teles";
    manager.rename(&second.0, new, &no_timer()).await.unwrap();
    assert_eq!(second.read(), OpenWindow { title: new.into(), ..before });
    assert_eq!(main.read().title, title);
    assert_eq!(manager.find(&pattern(false)).await.unwrap().unwrap().id, second.0.id);

    second.freeze(Duration::from_secs(4));
    assert!(manager.rename(&second.0, title, &no_timer()).await.is_err());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(second.read().title, new, "it does not obey later");
}

#[tokio::test]
async fn only_a_projector_that_fills_the_screen_of_the_tvs_is_closed() {
    let _desktop = DESKTOP.lock().await;
    let target = screen().await;
    if target.id.is_empty() {
        println!("skipped: this computer does not identify its screen");
        return;
    }
    let title = "Proyector - Fuente: Teles";
    let (projector, normal) = (TestWindow::open_projector(title, target.area()), TestWindow::open(title, false));
    let manager = manager();
    let program = std::env::current_exe().unwrap().file_stem().unwrap().to_string_lossy().into_owned();
    let pattern = WindowPattern { title: "Proyector".into(), process: program, ..Default::default() };
    assert_eq!(manager.find_all(&pattern).await.unwrap().len(), 2);
    assert!(manager.close_projector(&normal.0, &pattern, &target, &no_timer()).await.is_err());

    projector.freeze(Duration::from_secs(4));
    assert!(manager.close_projector(&projector.0, &pattern, &target, &no_timer()).await.is_err());
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert_eq!(manager.find_all(&pattern).await.unwrap().len(), 2, "it does not obey later");

    manager.close_projector(&projector.0, &pattern, &target, &no_timer()).await.unwrap();
    assert!(soon(async || manager.find_all(&pattern).await.unwrap() == [normal.0.clone()]).await);
}

#[tokio::test]
async fn a_menu_is_closed_only_if_it_still_belongs_to_its_owner() {
    let _desktop = DESKTOP.lock().await;
    let (panel, other) =
        (TestWindow::open_with("Participantes (2)", false, Owned::Menu), TestWindow::open("Otra", false));
    let manager = manager();
    let class = "ControlAvMenu";
    let menus = manager.owned_by(&panel.0, class).await.unwrap();
    let [menu] = menus.as_slice() else { panic!("one menu: {menus:?}") };
    assert!(manager.owned_by(&other.0, class).await.unwrap().is_empty());
    assert!(manager.owned_by(&panel.0, "Otra").await.unwrap().is_empty());
    assert!(manager.close_menu(menu, &other.0, class, &no_timer()).await.is_err(), "another owner");
    assert!(manager.close_menu(&panel.0, &panel.0, class, &no_timer()).await.is_err(), "never the panel itself");

    manager.close_menu(menu, &panel.0, class, &no_timer()).await.unwrap();
    assert!(soon(async || manager.owned_by(&panel.0, class).await.unwrap().is_empty()).await);
    let still = WindowPattern { title: "Participantes (2)".into(), ..Default::default() };
    assert_eq!(manager.find(&still).await.unwrap(), Some(panel.0.clone()), "the panel stays");
    // Closed already: nothing to do.
    manager.close_menu(menu, &panel.0, class, &no_timer()).await.unwrap();
}

#[tokio::test]
async fn raising_changes_only_the_order() {
    let _desktop = DESKTOP.lock().await;
    let (below, above) = (TestWindow::open("Abajo", false), TestWindow::open("Arriba", false));
    let manager = manager();
    for window in [&below, &above, &below] {
        let before = window.read();
        manager.raise(&window.0, &no_timer()).await.unwrap();
        assert!(is_seen(&manager, window, &screen().await).await);
        assert_eq!(window.read(), before);
    }
}

#[tokio::test]
async fn a_window_always_on_top_is_covered_only_for_a_while() {
    let _desktop = DESKTOP.lock().await;
    let (normal, rival) = (TestWindow::open("Normal", false), TestWindow::open("Siempre encima", true));
    let manager = manager();
    manager.raise(&normal.0, &no_timer()).await.unwrap();
    assert!(is_seen(&manager, &normal, &screen().await).await);
    assert!(normal.read().topmost);
    manager.raise(&rival.0, &no_timer()).await.unwrap();
    assert!(is_seen(&manager, &rival, &screen().await).await);
    assert_eq!((normal.read().topmost, rival.read().topmost), (false, true));
}

#[tokio::test]
async fn a_moved_window_returns_to_its_place() {
    let _desktop = DESKTOP.lock().await;
    let target = screen().await;
    if target.id.is_empty() {
        println!("skipped: this computer does not identify its screen");
        return;
    }
    let window = TestWindow::open("Viajera", false);
    let manager = manager();
    let saved = manager.placement(&window.0).await.unwrap();
    manager.move_to(&window.0, &target, &no_timer()).await.unwrap();
    let there = window.read();
    println!("{there:#?}");
    assert!(there.maximized && !there.topmost);
    let placement = manager.placement(&window.0).await.unwrap();
    assert_eq!(placement.display, target.index);

    manager.restore(&window.0, &saved, &no_timer()).await.unwrap();
    assert!(is_at(&manager, &window, &saved).await);

    // And also back to being maximized.
    manager.restore(&window.0, &placement, &no_timer()).await.unwrap();
    assert!(is_at(&manager, &window, &placement).await);
}

#[tokio::test]
async fn nothing_moves_on_the_screen_of_the_timer() {
    let _desktop = DESKTOP.lock().await;
    let (below, _above) = (TestWindow::open("Abajo", false), TestWindow::open("Arriba", false));
    let manager = manager();
    let target = screen().await;
    let saved = manager.placement(&below.0).await.unwrap();
    let mut config = Config::default();
    config.displays.monitors.timer = if target.id.is_empty() { "otra".into() } else { target.id.clone() };
    config.timer.program = "timer".into();
    let guard = TimerGuard::new(&config, false).unwrap();
    // Only these: the rest of the desktop changes by itself.
    let ours = || {
        let mut windows = read_desk(0).unwrap().windows;
        windows.retain(|window| window.class_name == "ControlAvTest");
        windows
    };
    let before = ours();
    assert!(manager.raise(&below.0, &guard).await.is_err());
    assert!(manager.move_to(&below.0, &target, &guard).await.is_err());
    let elsewhere = Placement { frame: saved.frame.grown(-50), area: saved.area.grown(-50), ..saved };
    assert!(manager.restore(&below.0, &elsewhere, &guard).await.is_err());
    assert_eq!(ours(), before);
}

#[tokio::test]
async fn a_frozen_window_fails_soon_and_does_not_obey_later() {
    let _desktop = DESKTOP.lock().await;
    let (frozen, above) = (TestWindow::open("Congelada", false), TestWindow::open("Arriba", false));
    let manager = manager();
    let saved = manager.placement(&frozen.0).await.unwrap();
    let elsewhere = Placement { frame: saved.frame.grown(-50), area: saved.area.grown(-50), ..saved.clone() };
    manager.raise(&above.0, &no_timer()).await.unwrap();
    frozen.freeze(Duration::from_secs(8));

    let start = Instant::now();
    // Reading never waits for it.
    assert!(manager.placement(&frozen.0).await.is_ok());
    assert!(manager.list().await.unwrap().iter().any(|window| window.pattern.title == "Congelada"));
    assert!(start.elapsed() < Duration::from_secs(1), "{:?}", start.elapsed());
    let error = manager.raise(&frozen.0, &no_timer()).await.unwrap_err().to_string();
    assert!(error.contains("no responde"), "{error}");
    assert!(manager.restore(&frozen.0, &elsewhere, &no_timer()).await.is_err());
    assert!(start.elapsed() < Duration::from_secs(6), "{:?}", start.elapsed());

    // Given up while waiting for the answer, like a step that runs out of time.
    let given_up = tokio::time::timeout(Duration::from_millis(200), manager.raise(&frozen.0, &no_timer())).await;
    assert!(given_up.is_err());

    tokio::time::sleep(Duration::from_secs(9).saturating_sub(start.elapsed())).await;
    assert!(is_seen(&manager, &above, &screen().await).await);
    assert_eq!(manager.placement(&frozen.0).await.unwrap(), saved);
    assert!(!frozen.read().topmost);
    // Now it answers, and it can be raised as usual.
    manager.raise(&frozen.0, &no_timer()).await.unwrap();
    assert!(is_seen(&manager, &frozen, &screen().await).await);
}

/// Only where there are two screens, so CI skips it.
#[tokio::test]
async fn a_maximized_window_works_next_to_the_timer() {
    let _desktop = DESKTOP.lock().await;
    let screens = WindowsDisplays.list().await.unwrap();
    println!("{screens:#?}");
    let [timer, tv] = screens.as_slice() else {
        println!("skipped: it needs two screens");
        return;
    };
    let mut config = Config::default();
    config.displays.monitors.timer = timer.id.clone();
    config.timer.program = "timer".into();
    let guard = TimerGuard::new(&config, false).unwrap();
    let manager = manager();
    let (one, other) = (TestWindow::open("Una", false), TestWindow::open("Otra", false));
    // Whatever is on the screen of the timer stays there.
    let start = manager.placement(&one.0).await.unwrap();
    if start.display == timer.index {
        assert!(manager.move_to(&one.0, tv, &guard).await.is_err());
        assert_eq!(manager.placement(&one.0).await.unwrap(), start);
    }
    for window in [&one, &other] {
        manager.move_to(&window.0, tv, &no_timer()).await.unwrap();
    }
    println!("{:#?}", one.read());
    for window in [&one, &other] {
        manager.raise(&window.0, &guard).await.unwrap();
        assert!(is_seen(&manager, window, tv).await);
        assert!(manager.move_to(&window.0, timer, &guard).await.is_err());
        assert!(manager.restore(&window.0, &start, &guard).await.is_err() || start.display == tv.index);
    }
    manager.restore(&one.0, &start, &no_timer()).await.unwrap();
    assert!(is_at(&manager, &one, &start).await);
}
