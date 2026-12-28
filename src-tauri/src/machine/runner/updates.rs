//! When an update may be installed. Installing closes the app, so it only happens when the
//! volunteer asks for it, nothing is going on, and Zoom is not in a meeting.

use super::*;
use crate::platform::Source;

const CHECK_LIMIT: Duration = Duration::from_secs(20);
const DOWNLOAD_LIMIT: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum UpdateStage {
    Available,
    /// The app can still be used normally.
    Downloading,
    /// The app is about to close, so every button is off.
    Installing,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct UpdateOffer {
    pub version: String,
    pub stage: UpdateStage,
    /// Why it cannot be installed now.
    pub blocked: Option<String>,
}

pub(super) struct PendingUpdate {
    version: String,
    pub(super) stage: UpdateStage,
    meeting: Option<String>,
}

impl Inner {
    fn update_block(&self) -> Option<String> {
        if self.occupied() {
            return Some("Espera a que termine la acción en curso.".into());
        }
        if self.state != AppState::Idle {
            return Some("Se podrá instalar cuando el estado sea «Todo normal».".into());
        }
        self.update.as_ref().and_then(|update| update.meeting.clone())
    }

    pub(super) fn update_offer(&self) -> Option<UpdateOffer> {
        let update = self.update.as_ref()?;
        Some(UpdateOffer { version: update.version.clone(), stage: update.stage, blocked: self.update_block() })
    }

    /// Moves the update to the next stage, only if it is in `from` and nothing blocks it.
    fn advance_update(&mut self, from: UpdateStage, to: UpdateStage, meeting: Option<String>) -> Result<(), String> {
        let Some(update) = self.update.as_mut().filter(|update| update.stage == from) else {
            return Err("No hay una actualización por instalar.".into());
        };
        update.meeting = meeting;
        if let Some(reason) = self.update_block() {
            return Err(reason);
        }
        self.set_update_stage(to);
        Ok(())
    }

    fn set_update_stage(&mut self, stage: UpdateStage) {
        if let Some(update) = &mut self.update {
            update.stage = stage;
        }
    }
}

impl Engine {
    /// Not knowing counts as being in a meeting. The simulated Zoom is always in a meeting, and
    /// published builds that still use it could never be updated, so only a real one counts.
    async fn meeting_block(&self) -> Option<String> {
        if self.platform.sources.zoom == Source::Simulated {
            return None;
        }
        let unknown = || Some("No se pudo comprobar si Zoom está en una reunión.".into());
        let Some(zoom) = &self.platform.zoom else { return unknown() };
        let config = self.config();
        match within(READ_LIMIT, zoom.in_meeting(&config)).await {
            Ok(false) => None,
            Ok(true) => Some("Se podrá instalar cuando termine la reunión de Zoom.".into()),
            Err(_) => unknown(),
        }
    }

    /// Looks for an update once, when the app opens. Without internet it only leaves a note.
    pub async fn check_for_update(&self) {
        let found = within(CHECK_LIMIT, self.platform.updater.check()).await;
        let meeting = self.meeting_block().await;
        {
            let mut inner = self.inner();
            match found {
                Ok(Some(version)) => {
                    inner.add_log(LogLevel::Info, format!("Hay una versión nueva: {version}"));
                    inner.update = Some(PendingUpdate { version, stage: UpdateStage::Available, meeting });
                }
                Ok(None) => {
                    inner.add_log(LogLevel::Info, concat!("La app está al día: versión ", env!("CARGO_PKG_VERSION")))
                }
                Err(_) => inner.add_log(
                    LogLevel::Info,
                    "No se pudo buscar actualizaciones. La app funciona igual; se buscará al volver a abrirla.",
                ),
            }
        }
        self.emit();
    }

    /// Keeps the reason shown next to the update current.
    pub(super) async fn refresh_update(&self) {
        if self.inner().update.is_none() {
            return;
        }
        let meeting = self.meeting_block().await;
        let changed = match &mut self.inner().update {
            Some(update) if update.meeting != meeting => {
                update.meeting = meeting;
                true
            }
            _ => false,
        };
        if changed {
            self.emit();
        }
    }

    /// "Ahora no": hidden until the app is opened again.
    pub fn dismiss_update(&self) {
        {
            let mut inner = self.inner();
            if inner.update.as_ref().is_some_and(|update| update.stage == UpdateStage::Available) {
                inner.update = None;
            }
        }
        self.emit();
    }

    /// On Windows a successful installation closes the app and never returns.
    pub async fn install_update(&self) -> Result<(), String> {
        let meeting = self.meeting_block().await;
        let ready = self.inner().advance_update(UpdateStage::Available, UpdateStage::Downloading, meeting);
        self.emit();
        ready?;

        let start = Instant::now();
        let result = self.download_and_install().await;
        self.note_time("Descargar e instalar la actualización", start, result.is_ok());
        {
            let mut inner = self.inner();
            match &result {
                Ok(()) => {
                    inner.update = None;
                    inner.add_log(LogLevel::Ok, "Actualización instalada");
                }
                Err(message) => {
                    inner.set_update_stage(UpdateStage::Available);
                    inner.add_log(LogLevel::Error, message);
                }
            }
        }
        self.emit();
        result
    }

    async fn download_and_install(&self) -> Result<(), String> {
        let updater = &self.platform.updater;
        within(DOWNLOAD_LIMIT, updater.download())
            .await
            .map_err(|error| format!("No se pudo descargar la actualización. {error}"))?;

        // The download takes a while and the meeting may have started meanwhile. From here on
        // the stage keeps every button off, so nothing can be interrupted halfway.
        let meeting = self.meeting_block().await;
        self.inner()
            .advance_update(UpdateStage::Downloading, UpdateStage::Installing, meeting)
            .map_err(|reason| format!("La actualización no se instaló. {reason}"))?;
        self.emit();
        self.stop_looking().await;

        // On Windows the app closes without coming back from here.
        self.log_file.write(Kind::Note, "La actualización ya se descargó. La app se cierra para instalarla");
        self.log_file.flush();
        updater.install().await.map_err(|error| format!("No se pudo instalar la actualización. {error}"))
    }
}
