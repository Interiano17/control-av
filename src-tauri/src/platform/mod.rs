//! What the app needs from Windows, OBS and Zoom. The state machine only knows these traits.
//!
//! Real implementations will live under `#[cfg(windows)]`. Until then every build uses `mock`,
//! except for updates, which are real in published builds.

use std::sync::Arc;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{ObsConfig, WindowPattern};

pub mod mock;

/// Messages reach the volunteer, so they are in Spanish and avoid jargon.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum PlatformError {
    #[error("No hay conexión con OBS. Revisa que esté abierto.")]
    ObsDisconnected,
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

#[derive(Clone, Debug, PartialEq)]
pub struct Display {
    pub index: u32,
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
    async fn connect(&self, config: &ObsConfig) -> Result<()>;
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
    pub windows: Arc<dyn WindowManager>,
    pub zoom: Arc<dyn ZoomController>,
    pub updater: Arc<dyn Updater>,
}
