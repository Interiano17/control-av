//! The two windows of JW Library. They have the same title, program and class, so what tells the one
//! for the TVs apart is its screen. The app gives it a title of its own, so OBS never takes the other.

use std::time::Duration;

use super::sequences::{act_and_verify, within, Limits};
use crate::config::Config;
use crate::platform::desk::MediaWindow;
use crate::platform::timer_guard::TimerGuard;
use crate::platform::{Platform, PlatformError, Result};

const LIMIT: Duration = Duration::from_secs(5);
pub const JW_MEDIA_MISSING: &str =
    "La ventana multimedia de JW Library no está en la pantalla de las teles. Ábrela y déjala ahí, sin minimizar.";

/// The window of JW Library on the TVs, or `None` if it is not there. Any doubt is an error.
pub async fn media_window(platform: &Platform, config: &Config) -> Result<Option<MediaWindow>> {
    let windows = &config.windows;
    if !windows.knows_jw_library() {
        return Err(PlatformError::Other(
            "Falta indicar en Configuración el programa y la clase de la ventana multimedia de JW Library.".into(),
        ));
    }
    let tv = config.displays.find_tv(&platform.displays.list().await?)?;
    platform.windows.find_media(&windows.jw_media, windows.jw_media_title.trim(), &tv).await
}

/// Gives that window its title if it does not have it. Returns the title it had.
pub async fn name_media_window(platform: &Platform, config: &Config) -> std::result::Result<Option<String>, String> {
    let title = config.windows.jw_media_title.trim();
    // What is missing is in "Revisar sistema". There is nothing to warn about before setting the app up.
    if !config.windows.knows_jw_library() || title.is_empty() {
        return Ok(None);
    }
    // Without the TVs there is nothing to name, and the light of the screens already says so.
    let displays = within(LIMIT, platform.displays.list()).await.map_err(|error| error.to_string())?;
    if config.displays.find_tv(&displays).is_err() {
        return Ok(None);
    }
    let read = || within(LIMIT, media_window(platform, config));
    let media = match read().await.map_err(|error| error.to_string())? {
        Some(media) if !media.has_title(title) => media,
        _ => return Ok(None),
    };
    let act = async {
        let guard = TimerGuard::new(config, platform.trial)?;
        platform.windows.rename(&media.window, title, &guard).await
    };
    let verify =
        || async { Ok(read().await?.is_some_and(|now| now.window.id == media.window.id && now.has_title(title))) };
    act_and_verify(Limits::new(&config.timing, false), act, verify).await?;
    Ok(Some(media.title_without(title)))
}
