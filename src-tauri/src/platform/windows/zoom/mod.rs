//! The real Zoom, read and used with MSAA and UI Automation. What the panel and its menus mean is decided in
//! `platform::zoom_panel` and `platform::zoom_menu`; here they are only read and pressed.
//!
//! Zoom only gives the rows of the panel that are in sight. The list is moved with a message of the
//! mouse wheel to that window (`zoom_search`), which moves neither the mouse nor the focus.
//!
//! Every action goes through the menu of the person in the participants panel, one menu at a time:
//! the person is looked for again, the menu button is pressed, the menu is waited for
//! (a window of `menu_class` owned by the panel), read, and either an option is chosen (with MSAA:
//! Zoom refuses Invoke there) or it is closed the way the settings say. Each step checks the one before.
//!
//! Both need COM, and a call can block while Zoom does not answer. So it runs on a thread
//! of its own that keeps COM ready, and each reading has a time limit. A thread that did not answer
//! in time is left behind: it ends by itself when it is free, and the next reading starts another one.
//!
//! An action on a menu goes on by itself when nobody waits for it anymore, for example when the time
//! of its step is up, but only to close the menu: it never chooses an option after that.

mod msaa;
mod press;
mod tree;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::oneshot;
use tokio::time::timeout;
use uiautomation::UIAutomation;

use ::windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use ::windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WHEEL_DELTA, WM_MOUSEWHEEL};

use super::RealPixels;
use crate::config::{Config, MenuClose, ZoomAccess};
use crate::platform::timer_guard::TimerGuard;
use crate::platform::zoom_menu::{self, MenuAction};
use crate::platform::zoom_panel::{self, Node};
use crate::platform::zoom_search::{self, Memory, Panel, Wanted};
use crate::platform::{
    Displays, Participant, ParticipantList, PlatformError, Result, WindowManager, WindowRef, ZoomController,
};
use press::ButtonPress;

/// Less than the limit of the reads that wait for it, so this one gives the reason.
const READ_LIMIT: Duration = Duration::from_secs(4);
/// How long a menu may take to open or to close.
const MENU_WAIT: Duration = Duration::from_secs(2);
const MENU_LOOK: Duration = Duration::from_millis(100);
/// Between two notches of the wheel, as when somebody turns it.
const NOTCH_PAUSE: Duration = Duration::from_millis(10);

type Automation = std::result::Result<UIAutomation, String>;
type Job = Box<dyn FnOnce(&Automation) + Send>;

struct Worker {
    jobs: mpsc::Sender<Job>,
    /// Tells this thread apart from the ones that come after it.
    number: u64,
}

pub struct UiaZoom(Arc<Zoom>);

struct Zoom {
    windows: Arc<dyn WindowManager>,
    displays: Arc<dyn Displays>,
    worker: Mutex<Option<Worker>>,
    /// Threads started so far.
    started: AtomicU64,
    /// Held while the list moves and from opening a menu until it is closed, so two never overlap.
    turn: tokio::sync::Mutex<Memory>,
}

/// A panel, and a point over its list if it is known.
type LastRead = (WindowRef, Option<(i32, i32)>);

/// The panel while somebody is looked for in it.
struct RealPanel<'a> {
    zoom: &'a Zoom,
    config: &'a Config,
    /// Set when nobody waits anymore. `None` if dropping the search is enough.
    given_up: Option<&'a AtomicBool>,
    /// The window read last, and where the list is in it.
    last: Mutex<Option<LastRead>>,
}

impl RealPanel<'_> {
    fn check_given_up(&self) -> Result<()> {
        self.given_up.map_or(Ok(()), given_up)
    }
}

#[async_trait]
impl Panel for RealPanel<'_> {
    async fn view(&self) -> Result<ParticipantList> {
        self.check_given_up()?;
        let (panel, list, list_at) = self.zoom.read_panel(self.config).await?;
        *lock(&self.last) = Some((panel, list_at));
        Ok(list)
    }

    async fn wheel(&self, notches: i32) -> Result<()> {
        // The panel may have been moved to the TVs since it was read.
        let panel = self.zoom.locate(self.config).await?;
        if !self.zoom.menus(&panel, self.config).await?.is_empty() {
            return Err(other(
                "La app necesita mover la lista de participantes de Zoom, y hay un menú abierto en ella. Ciérralo con Esc.",
            ));
        }
        let area = self.zoom.windows.placement(&panel).await?.area;
        let known = lock(&self.last).as_ref().filter(|(last, _)| last.id == panel.id).and_then(|(_, at)| *at);
        let inside = |(x, y): &(i32, i32)| {
            (area.x..area.x + area.width).contains(x) && (area.y..area.y + area.height).contains(y)
        };
        let at = known.filter(inside).unwrap_or((area.x + area.width / 2, area.y + area.height / 2));
        for _ in 0..notches.unsigned_abs() {
            self.check_given_up()?;
            turn_wheel(panel.id, at, notches > 0)?;
            tokio::time::sleep(NOTCH_PAUSE).await;
        }
        tokio::time::sleep(Duration::from_millis(self.config.timing.list_pause_ms.into())).await;
        Ok(())
    }
}

/// One notch of the wheel over a point of that window. Only a message for it: the mouse stays where it is.
fn turn_wheel(window: u64, (x, y): (i32, i32), down: bool) -> Result<()> {
    let delta = if down { -(WHEEL_DELTA as i16) } else { WHEEL_DELTA as i16 };
    // Both halves are 16 bits with sign: a screen may be to the left of the main one.
    let wparam = WPARAM(usize::from(delta as u16) << 16);
    let lparam = LPARAM(((u32::from(y as i16 as u16) << 16) | u32::from(x as i16 as u16)) as i32 as isize);
    let window = HWND(window as usize as *mut core::ffi::c_void);
    // SAFETY: the message carries only numbers.
    unsafe { PostMessageW(Some(window), WM_MOUSEWHEEL, wparam, lparam) }
        .map_err(|error| other(format!("Windows no dejó mover la lista de participantes de Zoom: {error}")))
}

/// A menu open on one person.
struct OpenMenu {
    panel: WindowRef,
    person: Participant,
    menu: WindowRef,
}

/// The error of the action, and the one of closing the menu after it, if any.
fn both<T>(done: Result<T>, closed: Result<()>) -> Result<T> {
    match (done, closed) {
        (done, Ok(())) => done,
        (Ok(_), Err(closing)) => Err(closing),
        (Err(error), Err(closing)) => Err(other(format!("{error} {closing}"))),
    }
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Until it is answered, dropping it leaves the thread behind.
struct Waiting<'a> {
    zoom: &'a Zoom,
    number: u64,
    abandoned: Arc<AtomicBool>,
    answered: bool,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        // If it had not started, it never will.
        self.abandoned.store(true, Ordering::SeqCst);
        let mut worker = lock(&self.zoom.worker);
        if worker.as_ref().is_some_and(|worker| worker.number == self.number) {
            *worker = None;
        }
    }
}

/// Set when nobody waits for the action anymore.
struct GiveUp(Arc<AtomicBool>);

impl Drop for GiveUp {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

fn given_up(flag: &AtomicBool) -> Result<()> {
    if flag.load(Ordering::SeqCst) {
        return Err(other("La acción ya se había dado por fallida."));
    }
    Ok(())
}

impl UiaZoom {
    pub fn new(windows: Arc<dyn WindowManager>, displays: Arc<dyn Displays>) -> Self {
        Self(Arc::new(Zoom {
            windows,
            displays,
            worker: Mutex::default(),
            started: AtomicU64::new(0),
            turn: tokio::sync::Mutex::default(),
        }))
    }

    /// Runs an action on a menu apart, so that it can still close the menu if nobody waits for it.
    async fn on_menu<T, F>(
        &self,
        config: &Config,
        id: &str,
        work: impl FnOnce(Arc<Zoom>, Config, String, Arc<AtomicBool>) -> F,
    ) -> Result<T>
    where
        T: Send + 'static,
        F: std::future::Future<Output = Result<T>> + Send + 'static,
    {
        let flag = Arc::new(AtomicBool::new(false));
        let _waiting = GiveUp(flag.clone());
        let task = tokio::spawn(work(self.0.clone(), config.clone(), id.to_string(), flag));
        task.await.unwrap_or_else(|_| Err(other("Ocurrió un error inesperado en la app.")))
    }

    async fn act(&self, config: &Config, id: &str, action: MenuAction) -> Result<()> {
        self.on_menu(
            config,
            id,
            move |zoom, config, id, flag| async move { zoom.act(&config, &id, action, &flag).await },
        )
        .await
    }
}

impl Zoom {
    /// Gives the job to the thread, starting one if there is none.
    fn send(&self, job: Job) -> Result<u64> {
        let mut worker = lock(&self.worker);
        if worker.is_none() {
            let (jobs, waiting) = mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("zoom-ui-automation".into())
                .spawn(move || {
                    // Where the list is must be in the same pixels as the windows.
                    let _pixels = RealPixels::new();
                    // It also starts COM on this thread.
                    let automation = UIAutomation::new().map_err(|error| error.to_string());
                    for job in waiting {
                        job(&automation);
                    }
                    msaa::forget();
                })
                .map_err(|error| other(format!("No se pudo preparar la lectura de Zoom: {error}")))?;
            let number = self.started.fetch_add(1, Ordering::SeqCst) + 1;
            *worker = Some(Worker { jobs, number });
        }
        let current = worker.as_ref().expect("there is one");
        let number = current.number;
        if current.jobs.send(job).is_err() {
            *worker = None;
            return Err(other("La lectura de Zoom se detuvo. Inténtalo otra vez."));
        }
        Ok(number)
    }

    async fn on_zoom<T: Send + 'static>(
        &self,
        work: impl FnOnce(&UIAutomation) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (answer, answered) = oneshot::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let skip = abandoned.clone();
        let job: Job = Box::new(move |automation| {
            if skip.load(Ordering::SeqCst) {
                return;
            }
            let result = match automation {
                Ok(automation) => work(automation),
                Err(error) => Err(other(format!("Windows no dejó usar UI Automation: {error}"))),
            };
            let _ = answer.send(result);
        });
        let number = self.send(job)?;
        let mut waiting = Waiting { zoom: self, number, abandoned, answered: false };
        let result = match timeout(READ_LIMIT, answered).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(other("La lectura de Zoom se detuvo. Inténtalo otra vez.")),
            Err(_) => {
                return Err(PlatformError::NoAnswer("Zoom no respondió a tiempo. Revisa que no esté congelado.".into()))
            }
        };
        waiting.answered = true;
        result
    }

    /// The panel, only where the app may use it.
    async fn locate(&self, config: &Config) -> Result<WindowRef> {
        zoom_panel::locate(self.windows.as_ref(), self.displays.as_ref(), config, true).await
    }

    /// The panel, who is in sight in it, and a point over the list if it is known.
    async fn read_panel(&self, config: &Config) -> Result<(WindowRef, ParticipantList, Option<(i32, i32)>)> {
        let panel = self.locate(config).await?;
        let window = panel.id;
        let (tree, list_at, path) = match config.zoom.panel_reading {
            ZoomAccess::Msaa => {
                let prefix = config.zoom.more_options.clone();
                let reading = self.on_zoom(move |_| msaa::read_panel(window, &prefix)).await?;
                (reading.tree, reading.list_at, reading.path)
            }
            ZoomAccess::UiAutomation => {
                let tree = self.on_zoom(move |automation| tree::read(automation, window)).await?;
                (tree, None, String::new())
            }
        };
        let people = zoom_panel::participants(&tree, &config.zoom)?;
        if people.is_empty() {
            return Err(zoom_panel::nobody_recognized(&tree, &path));
        }
        let total = zoom_panel::split_count(&panel.title).1;
        Ok((panel, ParticipantList { people, total, unsure: false }, list_at))
    }

    /// The panel with the person in sight in it, read again and without any doubt.
    async fn person(
        &self,
        config: &Config,
        id: &str,
        memory: &mut Memory,
        flag: &AtomicBool,
    ) -> Result<(WindowRef, Participant)> {
        let panel = RealPanel { zoom: self, config, given_up: Some(flag), last: Mutex::default() };
        let list = zoom_search::search(&panel, memory, &Wanted::Person(id.into())).await?;
        let person = zoom_panel::person_to_act_on(list, id)?;
        let last = lock(&panel.last).take();
        let (window, _) = last.ok_or_else(|| other("No se pudo leer el panel de participantes de Zoom."))?;
        Ok((window, person))
    }

    async fn menus(&self, panel: &WindowRef, config: &Config) -> Result<Vec<WindowRef>> {
        self.windows.owned_by(panel, config.zoom.menu_class.trim()).await
    }

    /// The menus of the panel once some are `open`, or once there are none; or what there is when
    /// the time is up.
    async fn wait_for_menus(&self, panel: &WindowRef, config: &Config, open: bool) -> Result<Vec<WindowRef>> {
        let deadline = tokio::time::Instant::now() + MENU_WAIT;
        loop {
            let menus = self.menus(panel, config).await?;
            if menus.is_empty() != open || tokio::time::Instant::now() >= deadline {
                return Ok(menus);
            }
            tokio::time::sleep(MENU_LOOK).await;
        }
    }

    async fn press_button(&self, config: &Config, panel: &WindowRef, name: &str, press: ButtonPress) -> Result<()> {
        let (window, prefix, name) = (panel.id, config.zoom.more_options.clone(), name.to_string());
        self.on_zoom(move |automation| press::press_button(automation, window, &prefix, &name, press)).await
    }

    async fn press_to_open(&self, config: &Config, panel: &WindowRef, name: &str) -> Result<()> {
        match config.zoom.menu_open {
            ZoomAccess::UiAutomation => self.press_button(config, panel, name, ButtonPress::Invoke).await,
            ZoomAccess::Msaa => {
                let (window, prefix, name) = (panel.id, config.zoom.more_options.clone(), name.to_string());
                self.on_zoom(move |_| msaa::press_menu_button(window, &prefix, &name)).await
            }
        }
    }

    /// Opens the menu of one person, and only that one.
    async fn open_menu(&self, config: &Config, id: &str, memory: &mut Memory, flag: &AtomicBool) -> Result<OpenMenu> {
        if config.zoom.menu_class.trim().is_empty() {
            return Err(other("Falta indicar en Configuración: clase de la ventana del menú de Zoom."));
        }
        let (panel, person) = self.person(config, id, memory, flag).await?;
        if !self.menus(&panel, config).await?.is_empty() {
            return Err(other(
                "Ya hay un menú abierto en el panel de participantes de Zoom. Ciérralo con Esc y vuelve a intentarlo.",
            ));
        }
        given_up(flag)?;
        let pressed = self.press_to_open(config, &panel, &person.name).await;
        let menus = self.wait_for_menus(&panel, config, true).await?;
        let menu = match (pressed, menus.as_slice()) {
            (Ok(()), [menu]) => menu.clone(),
            (pressed, menus) => {
                // A press that did not return in time may still have opened it.
                if let [menu] = menus {
                    let open = OpenMenu { panel, person, menu: menu.clone() };
                    let closed = self.close_menu(config, &open).await;
                    let error = pressed.err().unwrap_or_else(|| other("Zoom abrió el menú con un error."));
                    return both(Err(error), closed);
                }
                pressed?;
                return Err(other(match menus.len() {
                    0 => format!(
                        "Zoom no abrió el menú de {}. Si pasa siempre, prueba la otra forma de abrirlo, en Configuración.",
                        person.name
                    ),
                    count => format!("Zoom abrió {count} menús en el panel de participantes. Ciérralos con Esc."),
                }));
            }
        };
        let open = OpenMenu { panel, person, menu };
        if let Err(error) = self.check_place(config, &open.menu).await {
            let closed = self.close_menu(config, &open).await;
            return both(Err(error), closed);
        }
        Ok(open)
    }

    /// A menu that falls on the TVs or the timer is closed right away.
    async fn check_place(&self, config: &Config, menu: &WindowRef) -> Result<()> {
        let area = self.windows.placement(menu).await?.area;
        let forbidden = zoom_panel::forbidden_screens(&self.displays.list().await?, config, true)?;
        match zoom_panel::touches_forbidden(area, &forbidden) {
            Some(what) => Err(other(format!(
                "El menú de Zoom se abrió sobre la pantalla de {what}. Pon el panel de participantes más al centro del monitor del equipo AV."
            ))),
            None => Ok(()),
        }
    }

    async fn read_menu(&self, menu: &WindowRef) -> Result<Node> {
        let window = menu.id;
        self.on_zoom(move |automation| tree::read(automation, window)).await
    }

    /// Whether the menu went away by itself, as after choosing an option.
    async fn menu_gone(&self, config: &Config, open: &OpenMenu) -> Result<()> {
        if self.wait_for_menus(&open.panel, config, false).await?.is_empty() {
            return Ok(());
        }
        Err(other(format!("El menú de Zoom de {} sigue abierto. Ciérralo con Esc.", open.person.name)))
    }

    /// Closes the menu without choosing anything, the way the settings say, and checks it is gone.
    async fn close_menu(&self, config: &Config, open: &OpenMenu) -> Result<()> {
        if self.menus(&open.panel, config).await?.is_empty() {
            return Ok(());
        }
        let name = &open.person.name;
        match config.zoom.menu_close {
            MenuClose::Invoke => self.press_button(config, &open.panel, name, ButtonPress::Invoke).await?,
            MenuClose::Collapse => self.press_button(config, &open.panel, name, ButtonPress::Collapse).await?,
            MenuClose::CloseWindow => {
                // Only the trial app has the real Zoom.
                let guard = TimerGuard::new(config, true)?;
                let class = config.zoom.menu_class.trim();
                self.windows.close_menu(&open.menu, &open.panel, class, &guard).await?;
            }
        }
        self.menu_gone(config, open).await
    }

    /// Opens the menu of one person, chooses what `action` needs, and leaves no menu open.
    async fn act(&self, config: &Config, id: &str, action: MenuAction, flag: &AtomicBool) -> Result<()> {
        let mut memory = self.turn.lock().await;
        given_up(flag)?;
        let open = self.open_menu(config, id, &mut memory, flag).await?;
        let chosen = match self.read_menu(&open.menu).await {
            Ok(menu) => zoom_menu::choose(&menu, action, &config.zoom, &open.person),
            Err(error) => Err(error),
        };
        let text = match chosen {
            Ok(Some(text)) => text,
            // Already done, or nothing to choose.
            done => return both(done.map(|_| ()), self.close_menu(config, &open).await),
        };
        // Zoom may ignore an option chosen as soon as the menu opens.
        tokio::time::sleep(Duration::from_millis(config.timing.menu_pause_ms.into())).await;
        if let Err(error) = given_up(flag) {
            return both(Err(error), self.close_menu(config, &open).await);
        }
        let window = open.menu.id;
        let pressed = self.on_zoom(move |automation| press::press_option(automation, window, &text)).await;
        // Choosing closes the menu. If it is still there, it is closed like when nothing is chosen.
        let closed = match self.menu_gone(config, &open).await {
            Ok(()) => Ok(()),
            Err(_) => self.close_menu(config, &open).await,
        };
        both(pressed, closed)
    }

    /// Opens the menu of one person, reads it and closes it without choosing anything.
    async fn spotlighted(&self, config: &Config, id: &str, flag: &AtomicBool) -> Result<bool> {
        let mut memory = self.turn.lock().await;
        given_up(flag)?;
        let open = self.open_menu(config, id, &mut memory, flag).await?;
        let read = match self.read_menu(&open.menu).await {
            Ok(menu) => zoom_menu::spotlighted(&menu, &config.zoom, &open.person),
            Err(error) => Err(error),
        };
        both(read, self.close_menu(config, &open).await)
    }
}

#[async_trait]
impl ZoomController for UiaZoom {
    async fn in_meeting(&self, config: &Config) -> Result<bool> {
        let pattern = zoom_panel::meeting_pattern(config)?;
        Ok(!self.0.windows.find_all(&pattern).await?.is_empty())
    }

    async fn participants(&self, config: &Config) -> Result<ParticipantList> {
        Ok(self.0.read_panel(config).await?.1)
    }

    async fn search(&self, config: &Config, wanted: &Wanted) -> Result<ParticipantList> {
        let mut memory = self.0.turn.lock().await;
        let panel = RealPanel { zoom: &self.0, config, given_up: None, last: Mutex::default() };
        zoom_search::search(&panel, &mut memory, wanted).await
    }

    async fn spotlighted(&self, config: &Config, id: &str) -> Result<bool> {
        self.on_menu(config, id, |zoom, config, id, flag| async move { zoom.spotlighted(&config, &id, &flag).await })
            .await
    }

    async fn spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act(config, id, MenuAction::Spotlight).await
    }

    async fn add_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act(config, id, MenuAction::AddSpotlight).await
    }

    async fn remove_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act(config, id, MenuAction::RemoveSpotlight).await
    }

    async fn settle(&self) {
        drop(self.0.turn.lock().await);
    }
}
