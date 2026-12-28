//! "Probar ventanas", only in the trial app: one action on one window, without a sequence. Moving
//! windows is only part of the assignments, which still cannot be used with the real ones.

use std::collections::HashMap;

use super::*;
use crate::config::WindowRole;
use crate::machine::sequences::{act_and_verify, Limits};
use crate::platform::desk::Placement;
use crate::platform::PlatformError;

/// Where each window was before the test moved it.
pub(super) type Moved = Arc<Mutex<HashMap<WindowRole, Placement>>>;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum WindowTest {
    /// Above the others, on the screen where it is.
    Raise,
    MoveToTv,
    PutBack,
}

impl WindowTest {
    fn label(self) -> &'static str {
        match self {
            Self::Raise => "Poner encima",
            Self::MoveToTv => "Mover a las teles",
            Self::PutBack => "Regresar a su lugar",
        }
    }

    async fn act(self, context: &Context, role: WindowRole, moved: &Moved) -> crate::platform::Result<()> {
        let windows = &context.platform.windows;
        let guard = context.guard()?;
        let window = context.window(role).await?;
        match self {
            Self::Raise => windows.raise(&window, &guard).await,
            Self::MoveToTv => {
                let tv = context.tv().await?;
                let before = windows.placement(&window).await?;
                // Moving it twice must not forget where it really was.
                lock(moved).entry(role).or_insert(before);
                windows.move_to(&window, &tv, &guard).await
            }
            Self::PutBack => match saved(moved, role) {
                Some(placement) => windows.restore(&window, &placement, &guard).await,
                None => Err(PlatformError::Other("Esta prueba no ha movido esa ventana.".into())),
            },
        }
    }

    async fn verify(self, context: &Context, role: WindowRole, moved: &Moved) -> crate::platform::Result<bool> {
        let windows = &context.platform.windows;
        if self == Self::MoveToTv {
            return context.on_top_of_tv(role).await;
        }
        let window = context.window(role).await?;
        let placement = windows.placement(&window).await?;
        if self == Self::PutBack {
            return Ok(saved(moved, role).is_some_and(|saved| placement.matches(&saved)));
        }
        let displays = context.platform.displays.list().await?;
        let Some(display) = displays.iter().find(|display| display.index == placement.display) else {
            return Ok(false);
        };
        Ok(windows.topmost_on(display).await?.is_some_and(|top| top.id == window.id))
    }
}

fn lock(moved: &Moved) -> MutexGuard<'_, HashMap<WindowRole, Placement>> {
    moved.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn saved(moved: &Moved, role: WindowRole) -> Option<Placement> {
    lock(moved).get(&role).cloned()
}

impl Engine {
    pub async fn test_window(&self, role: WindowRole, test: WindowTest) -> Result<(), String> {
        if !self.platform.trial {
            return Err("Esto solo existe en la versión de pruebas.".into());
        }
        let label = format!("Prueba: {} ({})", test.label(), role.label());
        let context = {
            let mut inner = self.inner();
            if inner.busy() || inner.state != AppState::Idle {
                return Err("Las ventanas solo se prueban cuando el estado es «Todo normal».".into());
            }
            inner.running = Some(RunningStep { label: label.clone(), number: 1, total: 1 });
            self.context(inner.config.clone())
        };
        self.emit();

        let start = Instant::now();
        self.stop_looking().await;
        let moved = self.tested.clone();
        let result = guarded(async move {
            let limits = Limits::new(&context.config.timing, false);
            act_and_verify(limits, test.act(&context, role, &moved), || test.verify(&context, role, &moved)).await?;
            if test == WindowTest::PutBack {
                lock(&moved).remove(&role);
            }
            Ok(())
        })
        .await;
        self.note_time(&label, start, result.is_ok());
        {
            let mut inner = self.inner();
            inner.end_running(result.is_ok());
            match &result {
                Ok(()) => inner.add_log(LogLevel::Ok, label),
                Err(message) => inner.add_log(LogLevel::Error, format!("Falló: {label}. {message}")),
            }
        }
        self.emit();
        result
    }

    /// Title of the window that the app sees on the TVs, to compare it with what is really there.
    pub async fn shown_on_tv(&self) -> Result<Option<String>, String> {
        let config = self.config();
        let read = async {
            let tv = config.displays.find_tv(&self.platform.displays.list().await?)?;
            self.platform.windows.topmost_on(&tv).await
        };
        let shown = within(READ_LIMIT, read).await.map_err(|error| error.to_string())?;
        Ok(shown.map(|window| window.title))
    }
}
