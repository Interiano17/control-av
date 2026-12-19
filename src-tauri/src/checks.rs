//! "Revisar sistema": what has to be ready before the meeting.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{Config, WindowPattern};
use crate::machine::sequences::{own_participant, within};
use crate::platform::{Platform, PlatformError, Result};

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct CheckItem {
    pub label: String,
    pub ok: bool,
    /// What was found, or what to do about it.
    pub detail: String,
}

/// Lights in the top bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Health {
    pub obs: bool,
    pub zoom: bool,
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
    let (obs, zoom, jw, displays) = tokio::join!(
        within(LIMIT, async { Ok(platform.obs.is_connected().await) }),
        within(LIMIT, platform.zoom.in_meeting()),
        within(LIMIT, jw),
        within(LIMIT, check_displays(platform, config)),
    );
    Health {
        obs: obs.unwrap_or(false),
        zoom: zoom.unwrap_or(false),
        jw: jw.unwrap_or(false),
        displays: displays.is_ok(),
    }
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
    if !displays.iter().any(|display| display.index == config.displays.tv) {
        return Err(PlatformError::Other(format!("No aparece la pantalla {} (teles).", config.displays.tv)));
    }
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

async fn check_window(platform: &Platform, pattern: &WindowPattern, display: u32, place: &str) -> Result<String> {
    if pattern.is_empty() {
        return Err(PlatformError::Other("Falta indicar esta ventana en Configuración.".into()));
    }
    let Some(window) = platform.windows.find(pattern).await? else {
        return Err(PlatformError::Other("No está abierta.".into()));
    };
    if platform.windows.placement(&window).await?.display != display {
        return Err(PlatformError::Other(format!("Está abierta, pero debe estar en {place} (pantalla {display}).")));
    }
    Ok(format!("En {place}"))
}

pub async fn check_system(platform: &Platform, config: &Config) -> Vec<CheckItem> {
    let (windows, displays) = (&config.windows, &config.displays);
    let settings = async {
        let missing = config.missing();
        if missing.is_empty() {
            Ok("Completa".into())
        } else {
            Err(PlatformError::Other(format!("Falta: {}.", missing.join(", "))))
        }
    };
    let obs = async {
        platform.obs.connect(&config.obs).await?;
        Ok("Conectado".into())
    };
    let meeting = async {
        if platform.zoom.in_meeting().await? {
            Ok("En una reunión".into())
        } else {
            Err(PlatformError::NotInMeeting)
        }
    };
    let camera = async {
        let own = own_participant(platform, config).await?;
        if own.video_on {
            Ok("Encendida".into())
        } else {
            Err(PlatformError::CameraOff(own.name))
        }
    };

    // One at a time: reading the scenes needs the OBS connection made just before.
    let results = [
        ("Configuración", within(LIMIT, settings).await),
        ("Pantallas", within(LIMIT, check_displays(platform, config)).await),
        ("OBS", within(LIMIT, obs).await),
        ("Escenas de OBS", within(LIMIT, check_scenes(platform, config)).await),
        ("Reunión de Zoom", within(LIMIT, meeting).await),
        ("Nuestra cámara en Zoom", within(LIMIT, camera).await),
        (
            "Segunda ventana de Zoom",
            within(LIMIT, check_window(platform, &windows.zoom_second, displays.tv, "las teles")).await,
        ),
        (
            "Panel de participantes",
            within(
                LIMIT,
                check_window(platform, &windows.zoom_participants, displays.operator, "el monitor del equipo AV"),
            )
            .await,
        ),
        (
            "Ventana multimedia de JW Library",
            within(LIMIT, check_window(platform, &windows.jw_media, displays.tv, "las teles")).await,
        ),
    ];
    results
        .into_iter()
        .map(|(label, result)| {
            let (ok, detail) = match result {
                Ok(detail) => (true, detail),
                Err(error) => (false, error.to_string()),
            };
            CheckItem { label: label.into(), ok, detail }
        })
        .collect()
}
