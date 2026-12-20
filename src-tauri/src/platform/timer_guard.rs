//! Keeps the app away from the timer. Every action that changes a window needs a `TimerGuard`, and it
//! is checked again before each change, with what is on the screens at that moment.

use super::desk::{Area, Desk};
use super::{Display, PlatformError, Result, WindowRef};
use crate::config::Config;

#[derive(Clone)]
struct Timer {
    /// Identifier of its monitor.
    monitor: String,
    program: String,
}

/// Can only be made from settings that say where the timer is, so without them no window moves.
#[derive(Clone)]
pub struct TimerGuard {
    /// `None` when somebody said that this computer has no timer.
    timer: Option<Timer>,
}

fn other<T>(message: impl Into<String>) -> Result<T> {
    Err(PlatformError::Other(message.into()))
}

/// "Timer.exe" and "timer" are the same program.
pub fn same_program(one: &str, other: &str) -> bool {
    let clean = |name: &str| name.trim().to_lowercase().trim_end_matches(".exe").to_string();
    clean(one) == clean(other)
}

impl TimerGuard {
    /// `trial` is whether this build lets a computer have no timer.
    pub fn new(config: &Config, trial: bool) -> Result<Self> {
        if config.timer.absent && trial {
            return Ok(Self { timer: None });
        }
        let (monitor, program) = (&config.displays.monitors.timer, config.timer.program.trim());
        if monitor.is_empty() || program.is_empty() {
            return other(
                "La app no mueve ninguna ventana hasta saber cuál es el timer. Elige su pantalla y su programa en Configuración.",
            );
        }
        Ok(Self { timer: Some(Timer { monitor: monitor.clone(), program: program.into() }) })
    }

    /// Program of the timer, if there is one.
    pub fn program(&self) -> Option<&str> {
        self.timer.as_ref().map(|timer| timer.program.as_str())
    }

    /// Screen of the timer, if there is one. Not finding it is an error: it could be any of them.
    pub fn screen<'a>(&self, displays: &'a [Display]) -> Result<Option<&'a Display>> {
        let Some(timer) = &self.timer else { return Ok(None) };
        let mut found = displays.iter().filter(|display| display.id == timer.monitor);
        match (found.next(), found.next()) {
            (Some(screen), None) => Ok(Some(screen)),
            _ => other(
                "No aparece la pantalla del timer, y sin saber cuál es la app no mueve ninguna ventana. Revisa el cable, o elígela otra vez en Configuración.",
            ),
        }
    }

    /// Fails if changing this window, or leaving it at `destination`, could affect the timer.
    pub fn check(&self, desk: &Desk, window: &WindowRef, destination: Option<Area>) -> Result<()> {
        let open = desk.window(window)?;
        let (Some(timer), Some(screen)) = (&self.timer, self.screen(&desk.displays)?) else { return Ok(()) };
        if open.program.is_empty() {
            return other(format!(
                "Windows no dice de qué programa es la ventana «{}». La app no la toca, por si es la del timer.",
                open.title
            ));
        }
        if same_program(&open.program, &timer.program) {
            return other(format!("La ventana «{}» es del programa del timer, y la app nunca lo toca.", open.title));
        }
        // Windows moves the ones that belong together at the same time.
        let mut family = desk.windows.iter().filter(|other| other.root == open.root && !other.minimized);
        if let Some(there) = family.find(|window| desk.area(window).touches(screen.area())) {
            return other(format!("La ventana «{}» toca la pantalla del timer. Muévela a mano primero.", there.title));
        }
        if destination.is_some_and(|area| area.touches(screen.area())) {
            return other(format!(
                "El lugar de la ventana «{}» toca la pantalla del timer, y la app nunca la usa.",
                open.title
            ));
        }
        Ok(())
    }
}
