//! Whether the window behind each source of the projector is there to be seen. OBS shows a source even
//! when its window is closed or minimized, and then the TVs are empty.

use std::time::Duration;

use super::jw_windows::{media_window, JW_MEDIA_MISSING};
use super::sequences::within;
use super::zoom_windows::{main_window, second_window};
use crate::config::{Config, TvSource, ZoomWindow};
use crate::platform::{Platform, PlatformError, Result};

const LIMIT: Duration = Duration::from_secs(5);

fn other<T>(message: impl Into<String>) -> Result<T> {
    Err(PlatformError::Other(message.into()))
}

fn without_title<T>(window: &str, title: &str) -> Result<T> {
    other(format!(
        "La {window} todavía no se llama «{title}», que es lo que busca OBS. La app le pone ese nombre en unos \
         segundos; si no lo logra, pulsa «Revisar sistema»."
    ))
}

/// Whether that source shows the second window of Zoom, the one that needs a title.
pub fn shows_second(config: &Config, source: TvSource) -> bool {
    let sources = &config.obs.sources;
    match source {
        TvSource::JwLibrary => false,
        TvSource::Speaker => true,
        // With the same source for both, OBS shows the one of the speaker whatever was chosen.
        TvSource::Assignment => {
            sources.get(TvSource::Assignment) == sources.get(TvSource::Speaker)
                || config.zoom.assignment_window == ZoomWindow::Second
        }
    }
}

/// The window of that source is open, not minimized, and has the title that OBS looks for. Otherwise,
/// or with any doubt, the error says what to do. What each capture looks for is in "Revisar sistema".
pub async fn check(platform: &Platform, config: &Config, source: TvSource) -> Result<()> {
    within(LIMIT, async {
        match source {
            TvSource::JwLibrary => check_jw(platform, config).await,
            _ if shows_second(config, source) => check_second(platform, config).await,
            _ => check_main(platform, config).await,
        }
    })
    .await
}

async fn check_jw(platform: &Platform, config: &Config) -> Result<()> {
    let title = config.windows.jw_media_title.trim();
    if title.is_empty() {
        return other("Falta indicar en Configuración el título para la ventana multimedia de JW Library.");
    }
    match media_window(platform, config).await? {
        None => other(JW_MEDIA_MISSING),
        Some(media) if media.has_title(title) => Ok(()),
        Some(_) => without_title("ventana multimedia de JW Library", title),
    }
}

async fn check_second(platform: &Platform, config: &Config) -> Result<()> {
    let title = config.windows.zoom_second_title.trim();
    let Some(second) = second_window(platform, config).await? else {
        // Without the main one nobody knows which one is the second.
        main_window(platform, config).await?;
        return other("La segunda ventana de Zoom no está abierta. En Zoom, activa «Usar monitores duales».");
    };
    // Minimized, it is an error.
    platform.windows.placement(&second).await?;
    if second.title != title {
        return without_title("segunda ventana de Zoom", title);
    }
    Ok(())
}

async fn check_main(platform: &Platform, config: &Config) -> Result<()> {
    let main = main_window(platform, config).await?;
    platform.windows.placement(&main).await?;
    Ok(())
}
