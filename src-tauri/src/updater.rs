//! Real updates, published in GitHub Releases. The address and the public key are in `tauri.conf.json`.

use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tauri::AppHandle;
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::log_file;
use crate::platform::{PlatformError, Result, Updater};

const REQUEST_LIMIT: Duration = Duration::from_secs(15);
const STALLED_LIMIT: Duration = Duration::from_secs(30);

#[derive(Default)]
struct Found {
    update: Option<Update>,
    installer: Option<Vec<u8>>,
}

pub struct GithubUpdater {
    app: AppHandle,
    found: Mutex<Found>,
}

impl GithubUpdater {
    pub fn new(app: AppHandle) -> Self {
        Self { app, found: Mutex::default() }
    }

    fn found(&self) -> MutexGuard<'_, Found> {
        self.found.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

fn explain(error: tauri_plugin_updater::Error) -> PlatformError {
    use tauri_plugin_updater::Error;
    log_file::detail(&format!("updater: {error}"));
    PlatformError::Other(
        match error {
            Error::Reqwest(_) | Error::Network(_) => "Revisa la conexión a internet.",
            _ => "Avisa a quien mantiene la app.",
        }
        .into(),
    )
}

fn nothing_found() -> PlatformError {
    PlatformError::Other("Cierra y vuelve a abrir la app.".into())
}

#[async_trait]
impl Updater for GithubUpdater {
    async fn check(&self) -> Result<Option<String>> {
        let updater = self
            .app
            .updater_builder()
            .timeout(REQUEST_LIMIT)
            .configure_client(|client| client.read_timeout(STALLED_LIMIT))
            .build()
            .map_err(explain)?;
        let update = updater.check().await.map_err(explain)?;
        let version = update.as_ref().map(|update| update.version.clone());
        *self.found() = Found { update, installer: None };
        Ok(version)
    }

    async fn download(&self) -> Result<()> {
        let update = {
            let found = self.found();
            if found.installer.is_some() {
                return Ok(());
            }
            found.update.clone().ok_or_else(nothing_found)?
        };
        // Also verifies the signature.
        let installer = update.download(|_, _| {}, || {}).await.map_err(explain)?;
        self.found().installer = Some(installer);
        Ok(())
    }

    async fn install(&self) -> Result<()> {
        let found = self.found();
        let (Some(update), Some(installer)) = (&found.update, &found.installer) else {
            return Err(nothing_found());
        };
        update.install(installer).map_err(explain)?;
        // Windows never gets here: the installer closes the app and opens it again.
        self.app.request_restart();
        Ok(())
    }
}
