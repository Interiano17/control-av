//! What the app needs from Windows, OBS and Zoom. The state machine only knows these traits.
//!
//! Published builds only use `mock`, except for updates. The `real-equipment` feature, meant for the
//! trial app, replaces the parts that already have a real implementation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{Config, ObsConfig, ShortcutConfig, WindowPattern};
use crate::machine::state::Action;
use desk::{MediaWindow, Placement};
use mock::MockSystem;
use timer_guard::TimerGuard;
use zoom_search::Wanted;

pub mod desk;
pub mod mock;
#[cfg(feature = "real-equipment")]
mod obs;
#[cfg(feature = "real-equipment")]
pub mod shortcuts;
pub mod timer_guard;
#[cfg(all(windows, feature = "real-equipment"))]
mod windows;
pub mod zoom_menu;
pub mod zoom_panel;
pub mod zoom_search;
// Only the real Zoom needs it. Elsewhere it is still built, to be tested.
#[cfg(any(test, all(windows, feature = "real-equipment")))]
mod zoom_thread;

/// Where the answers of each part come from, so the interface never passes one off as another.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Source {
    Simulated,
    Real,
    /// The app does not control it. The volunteer does.
    ByHand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct Sources {
    pub obs: Source,
    pub displays: Source,
    pub windows: Source,
    pub zoom: Source,
}

impl Sources {
    pub const SIMULATED: Self = Self {
        obs: Source::Simulated,
        displays: Source::Simulated,
        windows: Source::Simulated,
        zoom: Source::Simulated,
    };

    pub fn any_simulated(self) -> bool {
        [self.obs, self.displays, self.windows, self.zoom].contains(&Source::Simulated)
    }

    /// Settings of simulated equipment never mix with the real ones.
    pub fn data_dir(self, base: &Path) -> PathBuf {
        if self == Self::SIMULATED {
            base.join("simulated")
        } else if self.any_simulated() {
            base.join("mixed")
        } else {
            base.into()
        }
    }
}

/// Messages reach the volunteer, so they are in Spanish and avoid jargon.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PlatformError {
    #[error("No hay conexión con OBS. Revisa que esté abierto.")]
    ObsDisconnected,
    #[cfg(feature = "real-equipment")]
    #[error("OBS no aceptó la contraseña. Revísala en Configuración.")]
    ObsPassword,
    #[cfg(feature = "real-equipment")]
    #[error("Esta versión de OBS es muy antigua. Actualízalo a la 30.2 o a una posterior.")]
    ObsOutdated,
    #[error("OBS no tiene una escena llamada \"{0}\".")]
    SceneNotFound(String),
    #[error("La escena \"{scene}\" de OBS no tiene una fuente llamada \"{name}\".")]
    SourceNotFound { scene: String, name: String },
    #[error("No se encontró la ventana: {0}.")]
    WindowNotFound(String),
    #[error("Hay {count} ventanas que coinciden: {titles}. Cierra la que sobra, o cambia en Configuración cómo reconocerla.")]
    SeveralWindows { count: usize, titles: String },
    #[error("La ventana «{0}» está minimizada. Ábrela primero.")]
    WindowMinimized(String),
    #[error("Zoom no está en una reunión.")]
    NotInMeeting,
    #[error("No se encontró a {0} en la reunión.")]
    ParticipantNotFound(String),
    /// The whole list could not be seen, so nobody knows whether they are in the meeting.
    #[error("{0} no se ve en el panel de participantes de Zoom. La app recorrió la lista y no pudo asegurar si está en la reunión. Búscalo a mano.")]
    ParticipantOutOfSight(String),
    #[error("{0} tiene la cámara apagada. Zoom solo puede destacar a alguien con la cámara encendida.")]
    CameraOff(String),
    /// It took too long.
    #[error("{0}")]
    NoAnswer(String),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, PlatformError>;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Display {
    /// Number in the name Windows gives to programs, like `\\.\DISPLAY4`. It may change when cables are
    /// reconnected, and Settings in Windows may show another one.
    pub index: u32,
    /// Identifies the monitor and the port it is connected to. Empty if Windows does not know it.
    pub id: String,
    pub name: String,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WindowRef {
    pub id: u64,
    pub title: String,
}

/// An open window, to choose it in Settings instead of typing how to recognize it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowInfo {
    /// What will recognize it next time.
    pub pattern: WindowPattern,
    /// Number of its screen.
    pub display: Option<u32>,
    pub minimized: bool,
    pub always_on_top: bool,
}

/// A screen as OBS numbers it. Its numbers are not the ones of Windows.
#[derive(Clone, Debug, PartialEq)]
pub struct ObsMonitor {
    pub index: u32,
    pub name: String,
    pub x: i32,
    pub y: i32,
}

/// The window that a window capture of OBS looks for.
#[derive(Clone, Debug, PartialEq)]
pub struct CaptureTarget {
    pub title: String,
    pub program: String,
    /// "El título debe coincidir", so it never takes another window of the same program.
    pub by_title: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    /// Zoom gives no identifier: the real one uses the name, which is why repeated names are a doubt.
    pub id: String,
    pub name: String,
    /// This laptop, marked "yo" by Zoom.
    pub me: bool,
    /// `false` while there is a doubt about it.
    pub video_on: bool,
    /// Why the app must not act on this person, in words for the volunteer.
    pub doubt: Option<String>,
}

/// The participants that can be read. Zoom only shows the rows that are in sight in its panel.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParticipantList {
    pub people: Vec<Participant>,
    /// How many Zoom says there are, or `None` if it is not known.
    pub total: Option<usize>,
    /// The list was gone through and it kept changing, so somebody may be missing from it.
    pub unsure: bool,
}

impl ParticipantList {
    /// Only then somebody who is not in it is not in the meeting. More people than Zoom says is not
    /// complete either: somebody left or was counted twice, and may be in the place of another one.
    pub fn complete(&self) -> bool {
        !self.unsure && self.total == Some(self.people.len())
    }
}

#[async_trait]
pub trait Obs: Send + Sync {
    /// Does nothing if it is already connected with these settings.
    async fn connect(&self, config: &ObsConfig) -> Result<()>;
    /// Same as `connect`, for calling on a timer: it does not insist with a rejected password.
    async fn reconnect(&self, config: &ObsConfig) -> Result<()>;
    async fn is_connected(&self) -> bool;
    async fn scenes(&self) -> Result<Vec<String>>;
    async fn current_scene(&self) -> Result<String>;
    async fn set_scene(&self, name: &str) -> Result<()>;
    /// Names of the sources of a scene, as OBS lists them.
    async fn sources(&self, scene: &str) -> Result<Vec<String>>;
    /// Whether a source is shown in a scene. Fails if the scene has it more than once.
    async fn source_shown(&self, scene: &str, source: &str) -> Result<bool>;
    async fn show_source(&self, scene: &str, source: &str, shown: bool) -> Result<()>;
    async fn monitors(&self) -> Result<Vec<ObsMonitor>>;
    /// Opens a full screen projector of a scene. OBS cannot close it: `WindowManager` does.
    async fn open_projector(&self, scene: &str, monitor: u32) -> Result<()>;
    /// Whether the virtual camera is on. Only reads.
    async fn virtual_camera(&self) -> Result<bool>;
    /// What a window capture looks for, or `None` if that source is something else. Only reads.
    async fn window_capture(&self, source: &str) -> Result<Option<CaptureTarget>>;
    /// Every window capture directly in a scene, with its name. Only reads.
    async fn window_captures(&self, scene: &str) -> Result<Vec<(String, CaptureTarget)>>;
}

#[async_trait]
pub trait Displays: Send + Sync {
    async fn list(&self) -> Result<Vec<Display>>;
}

/// Changing a window needs a `TimerGuard`. If the action is dropped before it ends, whatever had not
/// been done yet is never done.
#[async_trait]
pub trait WindowManager: Send + Sync {
    /// Windows that can be chosen in Settings.
    async fn list(&self) -> Result<Vec<WindowInfo>>;
    /// Fails if there are several. The app never picks one by itself.
    async fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>>;
    /// Every one that matches, to know whether there is any doubt.
    async fn find_all(&self, pattern: &WindowPattern) -> Result<Vec<WindowRef>>;
    /// The window of JW Library for the TVs. See `Desk::find_media`.
    async fn find_media(&self, pattern: &WindowPattern, title: &str, tv: &Display) -> Result<Option<MediaWindow>>;
    async fn placement(&self, window: &WindowRef) -> Result<Placement>;
    /// The window that is seen on one screen.
    async fn topmost_on(&self, display: &Display) -> Result<Option<WindowRef>>;
    /// Puts a window above the others without moving it.
    async fn raise(&self, window: &WindowRef, guard: &TimerGuard) -> Result<()>;
    /// Moves a window to a screen, maximized and on top.
    async fn move_to(&self, window: &WindowRef, display: &Display, guard: &TimerGuard) -> Result<()>;
    async fn restore(&self, window: &WindowRef, placement: &Placement, guard: &TimerGuard) -> Result<()>;
    /// Changes the title of a window, and of the one inside if it is a Store app. Only for the second
    /// one of Zoom and the one of JW Library for the TVs.
    async fn rename(&self, window: &WindowRef, title: &str, guard: &TimerGuard) -> Result<()>;
    /// Asks a projector of OBS to close, as pressing Esc on it. Refuses unless, read again right
    /// before, it still matches `pattern` and covers `display`.
    async fn close_projector(
        &self,
        window: &WindowRef,
        pattern: &WindowPattern,
        display: &Display,
        guard: &TimerGuard,
    ) -> Result<()>;
    /// Visible windows of this class whose owner is `owner`, like the menus of the Zoom panel.
    // Only the real Zoom uses menus. Elsewhere it is still built, to be tested.
    #[cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]
    async fn owned_by(&self, owner: &WindowRef, class_name: &str) -> Result<Vec<WindowRef>>;
    /// Asks a menu of Zoom to close without choosing anything. Refuses unless, read again right
    /// before, it is still of that class and still belongs to `owner`.
    // Only the real Zoom uses menus. Elsewhere it is still built, to be tested.
    #[cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]
    async fn close_menu(&self, menu: &WindowRef, owner: &WindowRef, class_name: &str, guard: &TimerGuard)
        -> Result<()>;
}

#[async_trait]
pub trait ZoomController: Send + Sync {
    /// `false` also when Zoom is closed. An error means it could not be known.
    async fn in_meeting(&self, config: &Config) -> Result<bool>;
    /// Reads the rows of the participants panel that are in sight, without moving anything. Refuses if
    /// it is on the screen of the TVs or of the timer (`zoom_panel::locate`), like everything below.
    async fn participants(&self, config: &Config) -> Result<ParticipantList>;
    /// Moves the list, only if it is needed, until `wanted` is in sight (`zoom_search::search`).
    async fn search(&self, config: &Config, wanted: &Wanted) -> Result<ParticipantList>;
    /// Whether one person is spotlighted. The list does not say it: the real one opens the menu of
    /// that person, reads it and closes it without choosing anything.
    ///
    /// This and the actions below look for the person in the panel again first, and never act on
    /// somebody with a doubt. `ParticipantNotFound` means that they are not in the meeting.
    async fn spotlighted(&self, config: &Config, id: &str) -> Result<bool>;
    /// Spotlights one person and replaces any other spotlight. Nothing to do if already spotlighted.
    async fn spotlight(&self, config: &Config, id: &str) -> Result<()>;
    /// Adds a spotlight to the ones there are. Nothing to do if already spotlighted.
    async fn add_spotlight(&self, config: &Config, id: &str) -> Result<()>;
    /// Nothing to do if not spotlighted.
    async fn remove_spotlight(&self, config: &Config, id: &str) -> Result<()>;
    /// Waits until nothing of the app moves the list or has a menu open. What was dropped halfway may
    /// still be closing its menu.
    async fn settle(&self) {}
}

#[async_trait]
pub trait Updater: Send + Sync {
    /// Version of the update, if there is one.
    async fn check(&self) -> Result<Option<String>>;
    async fn download(&self) -> Result<()>;
    /// Installs what was downloaded. The real one closes the app.
    async fn install(&self) -> Result<()>;
}

/// Keys that press a button of the app from any program.
pub trait Shortcuts: Send + Sync {
    /// Says what is wrong with keys that must not be saved.
    fn check(&self, config: &ShortcutConfig) -> std::result::Result<(), String>;
    /// Replaces the keys in use.
    fn apply(&self, config: &ShortcutConfig) -> AppliedShortcuts;
}

/// A key that works, to write it on its button.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct ShortcutKey {
    pub action: Action,
    /// As it was written in Settings.
    pub key: String,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct AppliedShortcuts {
    pub working: Vec<ShortcutKey>,
    /// A message for each one that does not work, and another one if the old ones could not be released.
    pub problems: Vec<String>,
}

#[derive(Clone)]
pub struct Platform {
    pub obs: Arc<dyn Obs>,
    pub displays: Arc<dyn Displays>,
    pub windows: Arc<dyn WindowManager>,
    /// `None` while the volunteer does everything in Zoom. A simulated Zoom next to real equipment
    /// would say that somebody was spotlighted when nothing happened. With `sources.zoom` by hand it
    /// is only read (`zoom_use`).
    pub zoom: Option<Arc<dyn ZoomController>>,
    pub updater: Arc<dyn Updater>,
    /// `None` unless this is the trial app, so the published one never takes keys from other programs.
    pub shortcuts: Option<Arc<dyn Shortcuts>>,
    pub sources: Sources,
    /// This is the trial app: windows can be tested one by one, and the computer may have no timer.
    pub trial: bool,
}

/// How much of Zoom the app takes care of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZoomUse {
    /// The volunteer does everything in Zoom.
    ByHand,
    /// The app reads the participants, and the volunteer spotlights. No build uses it now: it is
    /// the way back if Zoom stops accepting what the app does in its menus (`sources.zoom` by hand
    /// with a real `zoom` in `assemble`).
    Reads,
    Controls,
}

impl Platform {
    pub fn zoom_use(&self) -> ZoomUse {
        match (&self.zoom, self.sources.zoom) {
            (None, _) => ZoomUse::ByHand,
            (Some(_), Source::ByHand) => ZoomUse::Reads,
            (Some(_), _) => ZoomUse::Controls,
        }
    }

    /// Where the readings of Zoom come from, for the lights of "Revisar sistema".
    pub fn zoom_reading(&self) -> Source {
        match self.sources.zoom {
            Source::Simulated => Source::Simulated,
            _ if self.zoom.is_some() => Source::Real,
            _ => Source::ByHand,
        }
    }
}

/// The parts this build uses. The only place that decides what is real.
#[cfg(not(feature = "real-equipment"))]
pub fn assemble(simulator: &Arc<MockSystem>) -> Platform {
    simulator.platform()
}

/// The parts this build uses. The only place that decides what is real.
#[cfg(feature = "real-equipment")]
pub fn assemble(simulator: &Arc<MockSystem>) -> Platform {
    let simulated = simulator.platform();
    let platform = Platform {
        obs: Arc::new(obs::ObsWebSocket::default()),
        zoom: None,
        sources: Sources { obs: Source::Real, zoom: Source::ByHand, ..simulated.sources },
        trial: true,
        ..simulated
    };
    // Screens and windows go together: a real window cannot be on a simulated screen. Zoom is
    // controlled through the real windows. Elsewhere it stays by hand: a simulated Zoom never goes
    // with real equipment.
    #[cfg(windows)]
    let platform = {
        let manager: Arc<dyn WindowManager> = Arc::new(windows::manager::WindowsManager::default());
        let screens: Arc<dyn Displays> = Arc::new(windows::displays::WindowsDisplays);
        Platform {
            zoom: Some(Arc::new(windows::zoom::UiaZoom::new(manager.clone(), screens.clone()))),
            displays: screens,
            windows: manager,
            sources: Sources { displays: Source::Real, windows: Source::Real, zoom: Source::Real, ..platform.sources },
            ..platform
        }
    };
    platform
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_of_equipment_has_its_own_folder() {
        let base = Path::new("data");
        let real = Sources { obs: Source::Real, displays: Source::Real, windows: Source::Real, zoom: Source::ByHand };
        assert_eq!(Sources::SIMULATED.data_dir(base), base.join("simulated"));
        assert_eq!(Sources { windows: Source::Simulated, ..real }.data_dir(base), base.join("mixed"));
        assert_eq!(real.data_dir(base), base);
    }

    #[test]
    fn real_equipment_needs_the_feature() {
        let Platform { sources, trial, .. } = assemble(&MockSystem::new(std::time::Duration::ZERO));
        assert_eq!(trial, cfg!(feature = "real-equipment"));
        if trial {
            let windows = if cfg!(windows) { Source::Real } else { Source::Simulated };
            let zoom = if cfg!(windows) { Source::Real } else { Source::ByHand };
            assert_eq!(sources, Sources { obs: Source::Real, displays: windows, windows, zoom });
        } else {
            assert_eq!(sources, Sources::SIMULATED);
        }
    }
}
