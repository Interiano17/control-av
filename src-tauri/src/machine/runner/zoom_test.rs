//! "Probar Zoom", only in the trial app: reads the participants panel and shows what the app
//! understands of it, and tries the menu of one person at a time.

use super::*;
use crate::machine::sequences::{act_and_verify, Limits};
use crate::platform::zoom_search::Wanted;
use crate::platform::{Participant, ZoomController};

/// What can be tried on one person.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ZoomTest {
    /// Opens the menu, reads it and closes it without choosing anything.
    Check,
    Spotlight,
    AddSpotlight,
    RemoveSpotlight,
}

impl ZoomTest {
    fn label(self) -> &'static str {
        match self {
            Self::Check => "Ver si está destacado",
            Self::Spotlight => "Destacar",
            Self::AddSpotlight => "Añadir destacado",
            Self::RemoveSpotlight => "Quitar destacado",
        }
    }

    /// Whether the person must end spotlighted, for the ones that change something.
    fn expected(self) -> Option<bool> {
        match self {
            Self::Check => None,
            Self::Spotlight | Self::AddSpotlight => Some(true),
            Self::RemoveSpotlight => Some(false),
        }
    }
}

fn said(spotlighted: bool) -> &'static str {
    if spotlighted {
        "Está destacado, según su menú."
    } else {
        "No está destacado, según su menú."
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomReading {
    pub in_meeting: bool,
    pub participants: Vec<Participant>,
    /// How many Zoom says there are.
    pub total: Option<u32>,
    /// Whether everybody was seen. Otherwise somebody may be missing.
    pub complete: bool,
    /// How long going through the panel took, to know how it goes with many participants.
    pub milliseconds: u32,
}

impl Engine {
    pub async fn read_zoom(&self) -> Result<ZoomReading, String> {
        if !self.platform.trial {
            return Err("Esto solo existe en la versión de pruebas.".into());
        }
        let Some(zoom) = &self.platform.zoom else {
            return Err("En esta computadora la app no lee Zoom: solo lo hace en Windows.".into());
        };
        // It moves the list, and an action may need it.
        let mut interrupted = std::pin::pin!(self.interrupt.notified());
        interrupted.as_mut().enable();
        let _turn = self.start_looking()?;
        tokio::select! {
            biased;
            () = interrupted => {
                Err("La lectura se detuvo porque empezó una acción. Púlsala otra vez cuando termine.".into())
            }
            reading = self.read_panel(zoom.as_ref()) => reading,
        }
    }

    async fn read_panel(&self, zoom: &dyn ZoomController) -> Result<ZoomReading, String> {
        let config = self.config();
        let in_meeting = within(READ_LIMIT, zoom.in_meeting(&config)).await.map_err(|error| error.to_string())?;
        if !in_meeting {
            return Ok(ZoomReading { in_meeting, participants: vec![], total: None, complete: false, milliseconds: 0 });
        }
        let start = Instant::now();
        let limit = config.timing.one_look() + config.timing.search();
        let search = zoom.search(&config, &Wanted::Everybody);
        let list = within(limit, search).await.map_err(|error| error.to_string())?;
        let milliseconds = u32::try_from(start.elapsed().as_millis()).unwrap_or(u32::MAX);
        let total = list.total.and_then(|total| u32::try_from(total).ok());
        let complete = list.complete();
        Ok(ZoomReading { in_meeting, participants: list.people, total, complete, milliseconds })
    }

    /// One action on one person, checked by opening the menu again. Returns what was seen.
    pub async fn test_zoom(&self, participant: String, test: ZoomTest) -> Result<String, String> {
        if !self.platform.trial {
            return Err("Esto solo existe en la versión de pruebas.".into());
        }
        let Some(zoom) = self.platform.zoom.clone() else {
            return Err("En esta computadora la app no usa Zoom: solo lo hace en Windows.".into());
        };
        let label = format!("Prueba en Zoom: {} ({participant})", test.label());
        let config = {
            let mut inner = self.inner();
            if inner.busy() || inner.state != AppState::Idle {
                return Err("Zoom solo se prueba cuando el estado es «Todo normal».".into());
            }
            inner.running = Some(RunningStep { label: label.clone(), number: 1, total: 1 });
            inner.config.clone()
        };
        self.emit();

        let start = Instant::now();
        self.stop_looking().await;
        let result = guarded(async move {
            let id = participant.as_str();
            let Some(expected) = test.expected() else {
                let limit = config.timing.step() + config.timing.search();
                let spotlighted = within(limit, zoom.spotlighted(&config, id)).await.map_err(|error| error.to_string());
                return spotlighted.map(said);
            };
            let act = async {
                match test {
                    ZoomTest::Spotlight => zoom.spotlight(&config, id).await,
                    ZoomTest::AddSpotlight => zoom.add_spotlight(&config, id).await,
                    _ => zoom.remove_spotlight(&config, id).await,
                }
            };
            let verify = || async { Ok(zoom.spotlighted(&config, id).await? == expected) };
            act_and_verify(Limits::new(&config.timing, true), act, verify).await?;
            Ok(said(expected))
        })
        .await;
        self.note_time(&label, start, result.is_ok());
        {
            let mut inner = self.inner();
            inner.end_running(result.is_ok());
            match &result {
                Ok(seen) => inner.add_log(LogLevel::Ok, format!("{label}. {seen}")),
                Err(message) => inner.add_log(LogLevel::Error, format!("Falló: {label}. {message}")),
            }
        }
        self.emit();
        result.map(String::from)
    }
}
