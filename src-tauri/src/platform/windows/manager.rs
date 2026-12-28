//! Reads and changes the real windows. What may be done, and in which order, is in `platform::desk`.

use std::collections::HashMap;
use std::ffi::c_void;
use std::mem::size_of;

use ::windows::core::{Owned, BOOL, HSTRING, PWSTR};
use ::windows::Win32::Foundation::{
    GetLastError, ERROR_ACCESS_DENIED, ERROR_INVALID_WINDOW_HANDLE, HWND, LPARAM, RECT, WIN32_ERROR, WPARAM,
};
use ::windows::Win32::Graphics::Dwm::{
    DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE,
};
use ::windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromRect, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use ::windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use ::windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetAncestor, GetClassNameW, GetWindow, GetWindowLongW, GetWindowPlacement,
    GetWindowRect, GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible, IsZoomed,
    SendMessageTimeoutW, SetWindowPlacement, SetWindowPos, ShowWindow, GA_ROOTOWNER, GWL_EXSTYLE, GW_OWNER,
    HWND_NOTOPMOST, HWND_TOPMOST, SET_WINDOW_POS_FLAGS, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE, SW_SHOWNOACTIVATE, WINDOWPLACEMENT, WINDOW_EX_STYLE,
    WM_CLOSE, WM_NULL, WM_SETTEXT, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
};
use async_trait::async_trait;

use super::{displays, on_windows, text, Turn};
use crate::config::WindowPattern;
use crate::platform::desk::{self, Area, Desk, Hands, Kept, MediaWindow, OpenWindow, Placement};
use crate::platform::timer_guard::TimerGuard;
use crate::platform::{Display, PlatformError, Result, WindowInfo, WindowManager, WindowRef};

/// How long a window may take to answer before it counts as frozen.
const ANSWER_LIMIT_MS: u32 = 2000;
/// Windows shows Store apps inside a window of its own with this class.
const STORE_APP_FRAME: &str = "ApplicationFrameWindow";

pub struct WindowsManager {
    kept: Kept,
    /// Process of this app, whose windows do not count.
    own_process: u32,
}

impl Default for WindowsManager {
    fn default() -> Self {
        Self { kept: Kept::default(), own_process: std::process::id() }
    }
}

impl WindowsManager {
    async fn read<T: Send + 'static>(&self, work: impl FnOnce(Desk) -> Result<T> + Send + 'static) -> Result<T> {
        let own_process = self.own_process;
        on_windows(move |_| work(read_desk(own_process)?)).await
    }

    async fn change(&self, work: impl FnOnce(&mut RealHands, &Kept) -> Result<()> + Send + 'static) -> Result<()> {
        let (own_process, kept) = (self.own_process, self.kept.clone());
        on_windows(move |turn| work(&mut RealHands { own_process, turn }, &kept)).await
    }
}

#[async_trait]
impl WindowManager for WindowsManager {
    async fn list(&self) -> Result<Vec<WindowInfo>> {
        self.read(|desk| Ok(desk.choices())).await
    }

    async fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>> {
        let pattern = pattern.clone();
        self.read(move |desk| desk.find(&pattern)).await
    }

    async fn find_all(&self, pattern: &WindowPattern) -> Result<Vec<WindowRef>> {
        let pattern = pattern.clone();
        self.read(move |desk| Ok(desk.find_all(&pattern))).await
    }

    async fn find_media(&self, pattern: &WindowPattern, title: &str, tv: &Display) -> Result<Option<MediaWindow>> {
        let (pattern, title, tv) = (pattern.clone(), title.to_string(), tv.clone());
        self.read(move |desk| desk.find_media(&pattern, &title, &tv)).await
    }

    async fn placement(&self, window: &WindowRef) -> Result<Placement> {
        let (window, kept) = (window.clone(), self.kept.clone());
        self.read(move |desk| desk.placement(&window, &kept)).await
    }

    async fn topmost_on(&self, display: &Display) -> Result<Option<WindowRef>> {
        let screen = display.area();
        self.read(move |desk| Ok(desk.shown_on(screen).map(WindowRef::from))).await
    }

    async fn raise(&self, window: &WindowRef, guard: &TimerGuard) -> Result<()> {
        let (window, guard) = (window.clone(), guard.clone());
        self.change(move |hands, kept| desk::raise(hands, &guard, kept, &window)).await
    }

    async fn move_to(&self, window: &WindowRef, display: &Display, guard: &TimerGuard) -> Result<()> {
        let (window, display, guard) = (window.clone(), display.clone(), guard.clone());
        self.change(move |hands, kept| desk::move_to(hands, &guard, kept, &window, &display)).await
    }

    async fn restore(&self, window: &WindowRef, placement: &Placement, guard: &TimerGuard) -> Result<()> {
        let (window, placement, guard) = (window.clone(), placement.clone(), guard.clone());
        self.change(move |hands, kept| desk::restore(hands, &guard, kept, &window, &placement)).await
    }

    async fn rename(&self, window: &WindowRef, title: &str, guard: &TimerGuard) -> Result<()> {
        let (window, title, guard) = (window.clone(), title.to_string(), guard.clone());
        self.change(move |hands, _| desk::rename(hands, &guard, &window, &title)).await
    }

    async fn close_projector(
        &self,
        window: &WindowRef,
        pattern: &WindowPattern,
        display: &Display,
        guard: &TimerGuard,
    ) -> Result<()> {
        let (window, pattern, display, guard) = (window.clone(), pattern.clone(), display.clone(), guard.clone());
        self.change(move |hands, _| desk::close_projector(hands, &guard, &window, &pattern, &display)).await
    }

    async fn owned_by(&self, owner: &WindowRef, class_name: &str) -> Result<Vec<WindowRef>> {
        let (owner, class_name) = (owner.id, class_name.to_string());
        self.read(move |desk| Ok(desk.owned_by(owner, &class_name))).await
    }

    async fn close_menu(
        &self,
        menu: &WindowRef,
        owner: &WindowRef,
        class_name: &str,
        guard: &TimerGuard,
    ) -> Result<()> {
        let (menu, owner, class_name, guard) = (menu.clone(), owner.clone(), class_name.to_string(), guard.clone());
        self.change(move |hands, _| desk::close_menu(hands, &guard, &menu, &owner, &class_name)).await
    }
}

fn handle(id: u64) -> HWND {
    HWND(id as usize as *mut c_void)
}

fn id(window: HWND) -> u64 {
    window.0 as usize as u64
}

// Reading. Nothing here sends messages to a window, so a frozen one cannot block it.

fn read_desk(own_process: u32) -> Result<Desk> {
    let displays = displays::read()?;
    let mut found: Vec<HWND> = Vec::new();
    // SAFETY: the callback only receives the vector, and only during this call.
    unsafe { EnumWindows(Some(collect), LPARAM(&raw mut found as isize)) }
        .map_err(|_| PlatformError::Other("Windows no dijo qué ventanas hay.".into()))?;
    // Before leaving out the hidden ones: the toolbar of Zoom may be one of them.
    let owned = found.iter().filter_map(|window| Some((owner_of(*window)?, class_of(*window)))).collect();
    let mut programs = HashMap::new();
    // One that was closed just now has no information and is left out.
    let windows = found.into_iter().filter_map(|window| read_window(window, own_process, &mut programs)).collect();
    Ok(Desk { displays, windows, owned })
}

unsafe extern "system" fn collect(window: HWND, list: LPARAM) -> BOOL {
    // SAFETY: `list` is a vector that outlives the call that received it.
    unsafe { &mut *(list.0 as *mut Vec<HWND>) }.push(window);
    true.into()
}

/// `None` if it cannot be seen. Windows hides ("cloaks") the ones on other virtual desktops and the
/// Store apps that are asleep, but still says that they are visible.
fn read_window(window: HWND, own_process: u32, programs: &mut HashMap<u32, String>) -> Option<OpenWindow> {
    // SAFETY: these calls only read, and fail if the window no longer exists.
    unsafe {
        if !IsWindowVisible(window).as_bool() || attribute::<u32>(window, DWMWA_CLOAKED).unwrap_or(0) != 0 {
            return None;
        }
        let mut frame = RECT::default();
        GetWindowRect(window, &mut frame).ok()?;
        let class_name = class_of(window);
        let style = WINDOW_EX_STYLE(GetWindowLongW(window, GWL_EXSTYLE) as u32);
        let process = process_of(window);
        // The frame of a Store app belongs to Windows. Without the app inside, nobody knows whose it is.
        let framed = class_name == STORE_APP_FRAME;
        let inner = if framed { app_inside(window, process) } else { None };
        let program = match if framed { inner.map(process_of) } else { Some(process) } {
            Some(process) => programs.entry(process).or_insert_with(|| program_name(process)).clone(),
            None => String::new(),
        };
        Some(OpenWindow {
            id: id(window),
            title: title_of(window),
            program,
            class_name,
            owner: owner_of(window).unwrap_or(0),
            root: id(GetAncestor(window, GA_ROOTOWNER)),
            frame: area(frame),
            bounds: area(attribute(window, DWMWA_EXTENDED_FRAME_BOUNDS).unwrap_or(frame)),
            normal: normal_area(window)?,
            maximized: IsZoomed(window).as_bool(),
            minimized: IsIconic(window).as_bool(),
            topmost: style.contains(WS_EX_TOPMOST),
            overlay: style.contains(WS_EX_TRANSPARENT),
            own: process == own_process,
            inner: inner.map(|inner| WindowRef { id: id(inner), title: title_of(inner) }),
        })
    }
}

fn owner_of(window: HWND) -> Option<u64> {
    // SAFETY: it only reads, and fails if the window no longer exists or has no owner.
    unsafe { GetWindow(window, GW_OWNER) }.ok().map(id)
}

/// Read by Windows itself, so a frozen window cannot block it.
fn title_of(window: HWND) -> String {
    let mut title = [0; 512];
    // SAFETY: it only writes in the buffer, whose size it knows.
    unsafe { InternalGetWindowText(window, &mut title) };
    text(&title)
}

fn class_of(window: HWND) -> String {
    let mut class_name = [0; 256];
    // SAFETY: it only writes in the buffer, whose size it knows.
    unsafe { GetClassNameW(window, &mut class_name) };
    text(&class_name)
}

fn area(rect: RECT) -> Area {
    Area::from_edges(rect.left, rect.top, rect.right, rect.bottom)
}

fn rect(area: Area) -> RECT {
    RECT { left: area.x, top: area.y, right: area.x + area.width, bottom: area.y + area.height }
}

fn attribute<T: Default>(window: HWND, which: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: the size says how much may be written in `value`.
    unsafe { DwmGetWindowAttribute(window, which, (&raw mut value).cast(), size_of::<T>() as u32) }.ok()?;
    Some(value)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` is valid for writing.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// Window of the Store app inside a frame: the first one of another process.
fn app_inside(frame: HWND, frame_process: u32) -> Option<HWND> {
    let mut children: Vec<HWND> = Vec::new();
    // SAFETY: the callback only receives the vector, and only during this call.
    let _ = unsafe { EnumChildWindows(Some(frame), Some(collect), LPARAM(&raw mut children as isize)) };
    children.into_iter().find(|child| ![0, frame_process].contains(&process_of(*child)))
}

/// File name without extension, as Task Manager shows it in Details. Empty if Windows does not say.
fn program_name(process: u32) -> String {
    let mut path = [0; 1024];
    let mut length = path.len() as u32;
    // SAFETY: `length` is the size of the buffer, and `Owned` closes the handle.
    let read = unsafe {
        OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).and_then(|process| {
            let process = Owned::new(process);
            QueryFullProcessImageNameW(*process, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut length)
        })
    };
    if read.is_err() {
        return String::new();
    }
    let path = text(&path);
    let file = path.rsplit('\\').next().unwrap_or_default();
    match file.len().checked_sub(4).and_then(|end| Some((file.get(..end)?, file.get(end..)?))) {
        Some((name, extension)) if extension.eq_ignore_ascii_case(".exe") => name.into(),
        _ => file.into(),
    }
}

fn read_placement(window: HWND) -> ::windows::core::Result<WINDOWPLACEMENT> {
    let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: `length` says which structure is passed.
    unsafe { GetWindowPlacement(window, &mut placement) }?;
    Ok(placement)
}

/// Where it goes when it stops being maximized, in real pixels.
fn normal_area(window: HWND) -> Option<Area> {
    let normal = area(read_placement(window).ok()?.rcNormalPosition);
    let (x, y) = taskbar_shift(window, normal);
    Some(Area { x: normal.x + x, y: normal.y + y, ..normal })
}

/// Windows measures that place without counting a taskbar on the left or at the top.
fn taskbar_shift(window: HWND, place: Area) -> (i32, i32) {
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: these calls only read, and `cbSize` says which structure is passed.
    unsafe {
        let tool = WINDOW_EX_STYLE(GetWindowLongW(window, GWL_EXSTYLE) as u32).contains(WS_EX_TOOLWINDOW);
        let monitor = MonitorFromRect(&rect(place), MONITOR_DEFAULTTONEAREST);
        if tool || !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return (0, 0);
        }
    }
    (info.rcWork.left - info.rcMonitor.left, info.rcWork.top - info.rcMonitor.top)
}

// Changing. These calls wait for the window, so `desk::change` asks first whether it answers. The
// ones that do not wait (ASYNC) are avoided on purpose: a frozen window would obey them later, when
// the volunteer has already solved it some other way.

struct RealHands<'a> {
    own_process: u32,
    turn: &'a Turn,
}

fn explain(error: ::windows::core::Error) -> PlatformError {
    crate::log_file::detail(&format!("windows: {error}"));
    refused(WIN32_ERROR::from_error(&error).unwrap_or_default())
}

fn refused(error: WIN32_ERROR) -> PlatformError {
    PlatformError::Other(if error == ERROR_ACCESS_DENIED {
        "Windows no deja cambiar esa ventana, porque su programa se abrió como administrador. Ciérralo y ábrelo normal."
            .into()
    } else {
        "Windows no dejó cambiar la ventana.".into()
    })
}

fn set_position(id: u64, after: Option<HWND>, place: Area, flags: SET_WINDOW_POS_FLAGS) -> Result<()> {
    let flags = flags | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    // SAFETY: it fails if the window no longer exists.
    unsafe { SetWindowPos(handle(id), after, place.x, place.y, place.width, place.height, flags) }.map_err(explain)
}

impl Hands for RealHands<'_> {
    fn look(&self) -> Result<Desk> {
        read_desk(self.own_process)
    }

    fn wait_until_ready(&self, window: &WindowRef) -> Result<()> {
        // SAFETY: this message does nothing. It only shows whether the window answers.
        let (answered, error) = unsafe {
            let limit = ANSWER_LIMIT_MS;
            let answer =
                SendMessageTimeoutW(handle(window.id), WM_NULL, WPARAM(0), LPARAM(0), SMTO_ABORTIFHUNG, limit, None);
            (answer.0 != 0, GetLastError())
        };
        match error {
            _ if answered => Ok(()),
            ERROR_INVALID_WINDOW_HANDLE => Err(PlatformError::WindowNotFound(window.title.clone())),
            ERROR_ACCESS_DENIED => Err(refused(error)),
            _ => Err(PlatformError::Other(format!(
                "La ventana «{}» no responde. Espera a que su programa reaccione, o ciérralo y ábrelo otra vez.",
                window.title
            ))),
        }
    }

    fn still_wanted(&self) -> Result<()> {
        self.turn.check()
    }

    fn set_topmost(&mut self, id: u64, on: bool) -> Result<()> {
        let after = if on { HWND_TOPMOST } else { HWND_NOTOPMOST };
        set_position(id, Some(after), Area::default(), SWP_NOMOVE | SWP_NOSIZE)
    }

    fn place(&mut self, id: u64, area: Area) -> Result<()> {
        let window = handle(id);
        let (x, y) = taskbar_shift(window, area);
        let mut placement = read_placement(window).map_err(explain)?;
        // Stops being maximized and arrives in one go, without passing through the place it remembers.
        placement.flags = Default::default();
        placement.showCmd = SW_SHOWNOACTIVATE.0 as u32;
        placement.rcNormalPosition = rect(Area { x: area.x - x, y: area.y - y, ..area });
        // SAFETY: the structure comes from `GetWindowPlacement`, with its size.
        unsafe { SetWindowPlacement(window, &placement) }.map_err(explain)
    }

    fn maximize(&mut self, id: u64) -> Result<()> {
        // SAFETY: it does nothing if the window no longer exists. What it returns is not an error.
        let _ = unsafe { ShowWindow(handle(id), SW_MAXIMIZE) };
        Ok(())
    }

    fn set_frame(&mut self, id: u64, frame: Area) -> Result<()> {
        set_position(id, None, frame, SWP_NOZORDER)
    }

    /// If the time runs out, Windows drops the message, so the window does not change its title later.
    fn set_title(&mut self, id: u64, title: &str) -> Result<()> {
        let wanted = title;
        let title = HSTRING::from(title);
        let mut accepted = 0;
        // SAFETY: the text lives until the call returns, and Windows copies it for the other program.
        let (answered, error) = unsafe {
            let text = LPARAM(title.as_ptr() as isize);
            let (flags, limit) = (SMTO_ABORTIFHUNG, ANSWER_LIMIT_MS);
            let answer =
                SendMessageTimeoutW(handle(id), WM_SETTEXT, WPARAM(0), text, flags, limit, Some(&mut accepted));
            (answer.0 != 0, GetLastError())
        };
        // What the window answers matters less than the title it ends up with.
        if answered && (accepted != 0 || title_of(handle(id)) == wanted) {
            return Ok(());
        }
        Err(if answered { PlatformError::Other("La ventana no aceptó el título.".into()) } else { refused(error) })
    }

    /// The same request as the close button. A projector of OBS handles it as Esc. If the time runs
    /// out, Windows drops the message, as with the title.
    fn close(&mut self, id: u64) -> Result<()> {
        // SAFETY: the message carries no pointers.
        let (answered, error) = unsafe {
            let (flags, limit) = (SMTO_ABORTIFHUNG, ANSWER_LIMIT_MS);
            let answer = SendMessageTimeoutW(handle(id), WM_CLOSE, WPARAM(0), LPARAM(0), flags, limit, None);
            (answer.0 != 0, GetLastError())
        };
        match error {
            _ if answered => Ok(()),
            // It closed while answering.
            ERROR_INVALID_WINDOW_HANDLE => Ok(()),
            _ => Err(refused(error)),
        }
    }
}

#[cfg(test)]
#[path = "manager_tests.rs"]
mod tests;
