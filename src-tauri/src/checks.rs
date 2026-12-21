//! "Revisar sistema": what has to be ready before the meeting.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{Config, WindowPattern, WindowRole};
use crate::machine::sequences::{own_participant, within};
use crate::machine::zoom_windows::second_window;
use crate::platform::timer_guard::{same_program, TimerGuard};
use crate::platform::{Display, Platform, PlatformError, Result, Source, WindowRef, ZoomController};

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CheckStatus {
    Ok,
    Problem,
    /// The app cannot check it. The volunteer has to look.
    ByHand,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct CheckItem {
    pub label: String,
    /// A green light on something simulated says nothing about the real equipment.
    pub source: Source,
    pub status: CheckStatus,
    /// What was found, or what to do about it.
    pub detail: String,
}

/// Lights in the top bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Health {
    pub obs: bool,
    /// `None` when the app does not control Zoom and cannot know.
    pub zoom: Option<bool>,
    pub jw: bool,
    pub displays: bool,
}

pub async fn health(platform: &Platform, config: &Config) -> Health {
    let jw = async {
        if config.windows.jw_media.is_empty() {
            return Ok(false);
        }
        Ok(platform.windows.find(&config.windows.jw_media).await?.is_some())
    };
    let zoom = async {
        match &platform.zoom {
            Some(zoom) => Some(within(LIMIT, zoom.in_meeting()).await.unwrap_or(false)),
            None => None,
        }
    };
    let (obs, zoom, jw, displays) = tokio::join!(
        within(LIMIT, async { Ok(platform.obs.is_connected().await) }),
        zoom,
        within(LIMIT, jw),
        within(LIMIT, check_displays(platform, config)),
    );
    Health { obs: obs.unwrap_or(false), zoom, jw: jw.unwrap_or(false), displays: displays.is_ok() }
}

async fn check_displays(platform: &Platform, config: &Config) -> Result<String> {
    let displays = platform.displays.list().await?;
    let expected = config.displays.expected_count as usize;
    if displays.len() != expected {
        return Err(PlatformError::Other(format!(
            "Hay {} y deberían ser {expected}. Revisa los cables y el extensor HDMI.",
            displays.len()
        )));
    }
    config.displays.find_tv(&displays)?;
    Ok(format!("{expected} conectadas"))
}

async fn check_scenes(platform: &Platform, config: &Config) -> Result<String> {
    let scenes = platform.obs.scenes().await?;
    for wanted in [&config.obs.tv_scene, &config.obs.webcam_scene] {
        if wanted.trim().is_empty() {
            return Err(PlatformError::Other("Falta elegir las escenas en Configuración.".into()));
        }
        if !scenes.contains(wanted) {
            return Err(PlatformError::SceneNotFound(wanted.clone()));
        }
    }
    Ok("Encontradas".into())
}

/// `closed` is what to say when it is not there.
async fn open_window(platform: &Platform, pattern: &WindowPattern, closed: &str) -> Result<WindowRef> {
    if pattern.is_empty() {
        return Err(PlatformError::Other("Falta indicar esta ventana en Configuración.".into()));
    }
    platform.windows.find(pattern).await?.ok_or_else(|| PlatformError::Other(closed.into()))
}

async fn check_window(
    platform: &Platform,
    pattern: &WindowPattern,
    find: impl Fn(&[Display]) -> Result<Display>,
    place: &str,
    closed: &str,
) -> Result<String> {
    let window = open_window(platform, pattern, closed).await?;
    let display = find(&platform.displays.list().await?)?.index;
    if platform.windows.placement(&window).await?.display != display {
        return Err(PlatformError::Other(format!("Está abierta, pero debe estar en {place} (pantalla {display}).")));
    }
    Ok(format!("En {place}"))
}

async fn check_main_zoom_window(platform: &Platform, config: &Config) -> Result<String> {
    let closed = "No está abierta, o la app no reconoce su barra de herramientas.";
    let window = open_window(platform, &config.windows.pattern(WindowRole::ZoomMain), closed).await?;
    // Minimized, OBS cannot capture it.
    let display = platform.windows.placement(&window).await?.display;
    Ok(format!("Abierta, en la pantalla {display}"))
}

/// On the TVs, and with the title that OBS looks for.
async fn check_second_zoom_window(platform: &Platform, config: &Config) -> Result<String> {
    let pattern = config.windows.pattern(WindowRole::ZoomSecond);
    let closed = "No está abierta. En Zoom, activa «Usar monitores duales».";
    // Any doubt about which one it is goes before where it is.
    let second = if pattern.is_empty() { None } else { second_window(platform, config).await? };
    let place = check_window(platform, &pattern, |all| config.displays.find_tv(all), "las teles", closed).await?;
    let title = config.windows.zoom_second_title.trim();
    match second {
        Some(window) if window.title == title => Ok(format!("{place}, con el título «{title}»")),
        Some(window) => Err(PlatformError::Other(format!(
            "Se llama «{}» y debe llamarse «{title}», para que OBS la distinga. La app se lo pone sola; si no lo logra, el registro dice por qué.",
            window.title
        ))),
        None => Err(PlatformError::Other(
            "No se sabe si es la segunda, porque no se encontró la ventana principal.".into(),
        )),
    }
}

/// Whether the app knows what it must never touch. Without this it moves no window.
async fn check_timer(platform: &Platform, config: &Config) -> Result<String> {
    let guard = TimerGuard::new(config, platform.trial)?;
    let displays = platform.displays.list().await?;
    let (Some(screen), Some(program)) = (guard.screen(&displays)?, guard.program()) else {
        return Ok("Este equipo no tiene timer".into());
    };
    if !platform.windows.list().await?.iter().any(|window| same_program(&window.pattern.process, program)) {
        return Err(PlatformError::Other(format!(
            "Su pantalla está protegida, pero su programa ({program}) no se ve abierto. Si ya está abierto, elígelo otra vez en Configuración."
        )));
    }
    Ok(format!("La app no lo toca: pantalla {} y programa {program}", screen.index))
}

fn item(label: &str, source: Source, result: Result<String>) -> CheckItem {
    let (status, detail) = match result {
        Ok(detail) => (CheckStatus::Ok, detail),
        Err(error) => (CheckStatus::Problem, error.to_string()),
    };
    CheckItem { label: label.into(), source, status, detail }
}

fn by_hand(label: &str, detail: &str) -> CheckItem {
    CheckItem { label: label.into(), source: Source::ByHand, status: CheckStatus::ByHand, detail: detail.into() }
}

async fn check_meeting(zoom: &dyn ZoomController) -> Result<String> {
    if zoom.in_meeting().await? {
        Ok("En una reunión".into())
    } else {
        Err(PlatformError::NotInMeeting)
    }
}

async fn check_camera(platform: &Platform, config: &Config) -> Result<String> {
    let own = own_participant(platform, config).await?;
    if own.video_on {
        Ok("Encendida".into())
    } else {
        Err(PlatformError::CameraOff(own.name))
    }
}

pub async fn check_system(platform: &Platform, config: &Config) -> Vec<CheckItem> {
    let (windows, displays) = (&config.windows, &config.displays);
    let sources = platform.sources;
    let missing = config.missing(platform.zoom.is_none());
    let settings = if missing.is_empty() {
        Ok("Completa".into())
    } else {
        Err(PlatformError::Other(format!("Falta: {}.", missing.join(", "))))
    };
    let obs = async {
        platform.obs.connect(&config.obs).await?;
        Ok("Conectado".into())
    };

    // One at a time: reading the scenes needs the OBS connection made just before.
    let mut items = vec![
        item("Configuración", Source::Real, settings),
        item("Pantallas", sources.displays, within(LIMIT, check_displays(platform, config)).await),
        item("Timer", sources.windows, within(LIMIT, check_timer(platform, config)).await),
        item("OBS", sources.obs, within(LIMIT, obs).await),
        item("Escenas de OBS", sources.obs, within(LIMIT, check_scenes(platform, config)).await),
    ];
    if let Some(zoom) = &platform.zoom {
        let participants = check_window(
            platform,
            &windows.zoom_participants,
            |all| displays.find_operator(all),
            "el monitor del equipo AV",
            "No está abierta.",
        );
        items.extend([
            item("Reunión de Zoom", sources.zoom, within(LIMIT, check_meeting(zoom.as_ref())).await),
            item("Nuestra cámara en Zoom", sources.zoom, within(LIMIT, check_camera(platform, config)).await),
            item("Panel de participantes", sources.windows, within(LIMIT, participants).await),
        ]);
    } else {
        items.extend([
            by_hand("Reunión de Zoom", "Mira en Zoom que la reunión esté abierta."),
            by_hand("Nuestra cámara en Zoom", "Mira en Zoom que esté encendida."),
        ]);
    }
    let jw = check_window(platform, &windows.jw_media, |all| displays.find_tv(all), "las teles", "No está abierta.");
    items.extend([
        item(
            "Ventana principal de Zoom",
            sources.windows,
            within(LIMIT, check_main_zoom_window(platform, config)).await,
        ),
        item(
            "Segunda ventana de Zoom",
            sources.windows,
            within(LIMIT, check_second_zoom_window(platform, config)).await,
        ),
        item("Ventana multimedia de JW Library", sources.windows, within(LIMIT, jw).await),
    ]);
    items
}
