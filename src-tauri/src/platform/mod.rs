//! What the app needs from Windows, OBS and Zoom. The state machine only knows these traits.
//!
//! Published builds only use `mock`, except for updates. The `real-equipment` feature, meant for the
//! trial app, replaces the parts that already have a real implementation.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{ObsConfig, WindowPattern};
#[cfg(all(windows, feature = "real-equipment"))]
use windows::displays::WindowsDisplays;

use mock::MockSystem;

pub mod mock;
#[cfg(feature = "real-equipment")]
mod obs;
#[cfg(all(windows, feature = "real-equipment"))]
mod windows;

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

    /// Settings of simulated equipment never mix with the real ones.
    pub fn data_dir(self, base: &Path) -> PathBuf {
        if self == Self::SIMULATED {
            base.join("simulated")
        } else if [self.obs, self.displays, self.windows, self.zoom].contains(&Source::Simulated) {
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
    #[error("No se encontró la ventana: {0}.")]
    WindowNotFound(String),
    #[error("Zoom no está en una reunión.")]
    NotInMeeting,
    #[error("No se encontró a {0} en la reunión.")]
    ParticipantNotFound(String),
    #[error("{0} tiene la cámara apagada. Zoom solo puede destacar a alguien con la cámara encendida.")]
    CameraOff(String),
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

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub display: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub maximized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Participant {
    pub id: String,
    pub name: String,
    pub video_on: bool,
    pub spotlighted: bool,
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
}

#[async_trait]
pub trait Displays: Send + Sync {
    async fn list(&self) -> Result<Vec<Display>>;
}

#[async_trait]
pub trait WindowManager: Send + Sync {
    async fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>>;
    async fn placement(&self, window: &WindowRef) -> Result<Placement>;
    /// Window on top of the others on one screen.
    async fn topmost_on(&self, display: &Display) -> Result<Option<WindowRef>>;
    /// Puts a window above the others without moving it.
    async fn raise(&self, window: &WindowRef) -> Result<()>;
    /// Moves a window to a screen, maximized and on top.
    async fn move_to(&self, window: &WindowRef, display: &Display) -> Result<()>;
    async fn restore(&self, window: &WindowRef, placement: &Placement) -> Result<()>;
}

#[async_trait]
pub trait ZoomController: Send + Sync {
    /// `false` also when Zoom is closed. An error means it could not be known.
    async fn in_meeting(&self) -> Result<bool>;
    async fn participants(&self) -> Result<Vec<Participant>>;
    /// Spotlights one person and replaces any other spotlight.
    async fn spotlight(&self, id: &str) -> Result<()>;
    async fn add_spotlight(&self, id: &str) -> Result<()>;
    async fn remove_spotlight(&self, id: &str) -> Result<()>;
}

#[async_trait]
pub trait Updater: Send + Sync {
    /// Version of the update, if there is one.
    async fn check(&self) -> Result<Option<String>>;
    async fn download(&self) -> Result<()>;
    /// Installs what was downloaded. The real one closes the app.
    async fn install(&self) -> Result<()>;
}

#[derive(Clone)]
pub struct Platform {
    pub obs: Arc<dyn Obs>,
    pub displays: Arc<dyn Displays>,
    /// The screens of this computer, only to look at them in Settings. Present while the windows are
    /// still simulated, because those live on simulated screens.
    pub displays_preview: Option<Arc<dyn Displays>>,
    pub windows: Arc<dyn WindowManager>,
    /// `None` while the volunteer does it by hand. A simulated Zoom next to real equipment would
    /// say that somebody was spotlighted when nothing happened.
    pub zoom: Option<Arc<dyn ZoomController>>,
    pub updater: Arc<dyn Updater>,
    pub sources: Sources,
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
    Platform {
        obs: Arc::new(obs::ObsWebSocket::default()),
        zoom: None,
        #[cfg(windows)]
        displays_preview: Some(Arc::new(WindowsDisplays)),
        sources: Sources { obs: Source::Real, zoom: Source::ByHand, ..simulated.sources },
        ..simulated
    }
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
        let sources = assemble(&MockSystem::new(std::time::Duration::ZERO)).sources;
        if cfg!(feature = "real-equipment") {
            assert_eq!((sources.obs, sources.zoom), (Source::Real, Source::ByHand));
        } else {
            assert_eq!(sources, Sources::SIMULATED);
        }
    }
}
