//! The two meeting windows of Zoom. They have the same title, and OBS would take one for the other,
//! so the app gives the second one its own. It is the only thing that the app puts back by itself.

use std::time::Duration;

use super::sequences::{act_and_verify, within, Limits};
use crate::config::{Config, WindowPattern, WindowRole, WindowsConfig};
use crate::platform::timer_guard::{same_program, TimerGuard};
use crate::platform::{Platform, PlatformError, Result, WindowRef};

const LIMIT: Duration = Duration::from_secs(5);

fn other<T>(message: impl Into<String>) -> Result<T> {
    Err(PlatformError::Other(message.into()))
}

/// Whether the settings say everything that is needed to tell the windows apart.
fn is_configured(windows: &WindowsConfig) -> bool {
    let needed = [
        &windows.zoom_main.class_name,
        &windows.zoom_second.class_name,
        &windows.zoom_toolbar_class,
        &windows.zoom_second_title,
    ];
    needed.iter().all(|field| !field.trim().is_empty())
}

/// One of the meeting windows, with an explanation that never asks to close one during a meeting.
async fn find(platform: &Platform, pattern: &WindowPattern) -> Result<Option<WindowRef>> {
    match platform.windows.find(pattern).await {
        Err(PlatformError::SeveralWindows { count, .. }) => other(format!(
            "La app no distingue las ventanas de la reunión de Zoom (hay {count} iguales) y no cambia ninguna. \
             Avisa a quien mantiene la app."
        )),
        found => found,
    }
}

/// The main window, or an error that says why it is not known which one it is.
pub async fn main_window(platform: &Platform, config: &Config) -> Result<WindowRef> {
    let pattern = config.windows.pattern(WindowRole::ZoomMain);
    if pattern.is_empty() {
        return other("Falta indicar en Configuración la ventana principal de Zoom.");
    }
    match find(platform, &pattern).await? {
        Some(main) => Ok(main),
        None => other("La ventana principal de Zoom no está abierta, o la app no reconoce su barra de herramientas."),
    }
}

/// The second window, only when the main one is also there and there is no doubt about which is which.
pub async fn second_window(platform: &Platform, config: &Config) -> Result<Option<WindowRef>> {
    let windows = &config.windows;
    if !is_configured(windows) {
        return other(
            "Falta indicar en Configuración la clase de las dos ventanas de Zoom, la de su barra o el título de la \
             segunda.",
        );
    }
    let (main, second) = (windows.pattern(WindowRole::ZoomMain), windows.pattern(WindowRole::ZoomSecond));
    // Otherwise a mistake in Settings could give the title to a window of another program.
    let same_class = main.class_name.trim().eq_ignore_ascii_case(second.class_name.trim());
    if !same_class || !same_program(&main.process, &second.process) {
        return other("En Configuración, las dos ventanas de Zoom deben tener el mismo programa y la misma clase.");
    }
    let (main, second) = (find(platform, &main).await?, find(platform, &second).await?);
    let (Some(main), Some(second)) = (main, second) else { return Ok(None) };
    // Zoom changed between both readings.
    if main.id == second.id {
        return Ok(None);
    }
    if main.title == windows.zoom_second_title.trim() {
        return other(format!(
            "La ventana principal de Zoom se llama «{}», que es el título para la segunda. La app no cambia ninguna. \
             Revisa ese título en Configuración.",
            main.title
        ));
    }
    Ok(Some(second))
}

/// Gives the second window its title if it does not have it. Returns the title it had.
pub async fn name_second_window(platform: &Platform, config: &Config) -> std::result::Result<Option<String>, String> {
    // What is missing is in "Revisar sistema". There is nothing to warn about before setting the app up.
    if !is_configured(&config.windows) {
        return Ok(None);
    }
    let title = config.windows.zoom_second_title.trim();
    let read = || within(LIMIT, second_window(platform, config));
    let window = match read().await.map_err(|error| error.to_string())? {
        Some(window) if window.title != title => window,
        _ => return Ok(None),
    };
    let act = async {
        let guard = TimerGuard::new(config, platform.trial)?;
        platform.windows.rename(&window, title, &guard).await
    };
    let verify = || async { Ok(read().await?.is_some_and(|now| now.id == window.id && now.title == title)) };
    act_and_verify(Limits::new(&config.timing, false), act, verify).await?;
    Ok(Some(window.title))
}
