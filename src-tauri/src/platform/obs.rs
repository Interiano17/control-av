//! Real OBS, through its built-in WebSocket server. Works the same on Linux and Windows.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use obws::client::{Client, ConnectConfig, HandshakeError, DEFAULT_BROADCAST_CAPACITY};
use obws::error::Error;
use obws::requests::scene_items::SetEnabled;
use obws::requests::ui::{Location, OpenSourceProjector};
use obws::requests::EventSubscription;
use obws::responses::scene_items::SceneItem;
use obws::responses::{StatusCode, WebSocketCloseCode};
use serde_json::Value;
use tokio::time::timeout;

use super::*;

/// Two addresses may be tried, and together they must fit in the time a check may take.
const CONNECT_LIMIT: Duration = Duration::from_secs(2);
const ANSWER_LIMIT: Duration = Duration::from_secs(3);

#[derive(Clone, PartialEq)]
struct Address {
    host: String,
    port: u16,
    password: String,
}

#[derive(Default)]
struct Connection {
    client: Option<(Address, Arc<Client>)>,
    /// Why the last attempt with these settings failed. After a refused password, trying again would only
    /// fill OBS with warnings.
    failed: Option<(Address, PlatformError)>,
}

#[derive(Default)]
pub struct ObsWebSocket {
    connection: Mutex<Connection>,
    /// Only one attempt at a time.
    connecting: tokio::sync::Mutex<()>,
}

impl From<&ObsConfig> for Address {
    fn from(config: &ObsConfig) -> Self {
        Self { host: config.host.trim().into(), port: config.port, password: config.password.clone() }
    }
}

impl Address {
    /// Windows may try only one kind of address for "localhost", and OBS may listen on the other.
    fn hosts(&self) -> Vec<String> {
        match self.host.as_str() {
            "localhost" => vec!["127.0.0.1".into(), "[::1]".into()],
            host if host.contains(':') && !host.starts_with('[') => vec![format!("[{host}]")],
            host => vec![host.into()],
        }
    }

    async fn open(&self) -> Result<Client> {
        let mut result = Err(PlatformError::ObsDisconnected);
        for host in self.hosts() {
            result = self.open_host(&host).await;
            if !matches!(result, Err(PlatformError::ObsDisconnected)) {
                break;
            }
        }
        result
    }

    async fn open_host(&self, host: &str) -> Result<Client> {
        Client::connect_with_config(ConnectConfig {
            host,
            port: self.port,
            dangerous: None,
            password: Some(&self.password).filter(|password| !password.is_empty()),
            // Nothing is listened to, but this is how the client notices that OBS went away.
            event_subscriptions: Some(EventSubscription::NONE),
            broadcast_capacity: DEFAULT_BROADCAST_CAPACITY,
            connect_timeout: CONNECT_LIMIT,
        })
        .await
        .map_err(explain)
    }
}

fn explain(error: Error) -> PlatformError {
    // OBS being closed is normal, and it is tried every few seconds.
    if !matches!(error, Error::Connect(_) | Error::Timeout) {
        crate::log_file::detail(&format!("obs: {error}"));
    }
    match error {
        Error::Handshake(HandshakeError::ConnectionClosed(Some(details)))
            if u16::from(details.code) == WebSocketCloseCode::AuthenticationFailed as u16 =>
        {
            PlatformError::ObsPassword
        }
        Error::ObsStudioVersion(..) | Error::ObsWebsocketVersion(..) => PlatformError::ObsOutdated,
        Error::InvalidUri(_) => {
            PlatformError::Other("La dirección de OBS no es válida. Revísala en Configuración.".into())
        }
        Error::Api { code: StatusCode::NotReady, .. } => {
            PlatformError::Other("OBS todavía no está listo. Espera un momento.".into())
        }
        Error::Api { .. } | Error::DeserializeResponse(_) => {
            PlatformError::Other("OBS respondió algo inesperado. Avisa a quien mantiene la app.".into())
        }
        _ => PlatformError::ObsDisconnected,
    }
}

async fn answer<T>(request: impl Future<Output = obws::error::Result<T>>) -> std::result::Result<T, PlatformError> {
    match timeout(ANSWER_LIMIT, request).await {
        Ok(result) => result.map_err(explain),
        Err(_) => Err(PlatformError::Other("OBS no respondió. Revisa que siga abierto.".into())),
    }
}

/// Kind of the window capture of OBS on Windows.
const WINDOW_CAPTURE: &str = "window_capture";
/// "El título debe coincidir" in "Coincidencia de ventana". Without the setting OBS uses 0, the class.
const PRIORITY_TITLE: i64 = 1;

/// What a window capture looks for. OBS keeps the window as `title:class:program`, and writes `#` as
/// `#22` and `:` as `#3A` inside each part.
fn capture_target(kind: &str, settings: &Value) -> Option<CaptureTarget> {
    if kind != WINDOW_CAPTURE {
        return None;
    }
    let window = settings["window"].as_str().unwrap_or_default();
    let parts: Vec<&str> = window.split(':').collect();
    let read = |part: &str| part.replace("#3A", ":").replace("#22", "#");
    let (title, program) = match parts.as_slice() {
        [title, _, program] => (read(title), read(program)),
        _ => Default::default(),
    };
    Some(CaptureTarget { title, program, by_title: settings["priority"].as_i64().unwrap_or(0) == PRIORITY_TITLE })
}

impl ObsWebSocket {
    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Never connects by itself: a step must fail, not wait for OBS to come back.
    fn client(&self) -> Result<Arc<Client>> {
        let mut connection = self.connection();
        if connection.client.as_ref().is_some_and(|(_, client)| client.events().is_err()) {
            connection.client = None;
        }
        match (&connection.client, &connection.failed) {
            (Some((_, client)), _) => Ok(client.clone()),
            (None, Some((_, error))) => Err(error.clone()),
            (None, None) => Err(PlatformError::ObsDisconnected),
        }
    }

    fn connected_to(&self, address: &Address) -> bool {
        self.client().is_ok() && self.connection().client.as_ref().is_some_and(|(current, _)| current == address)
    }

    /// Asking first gives a clear message, and avoids guessing what each OBS error means.
    async fn check_scene(&self, scene: &str) -> Result<()> {
        if self.scenes().await?.iter().any(|known| known == scene) {
            Ok(())
        } else {
            Err(PlatformError::SceneNotFound(scene.into()))
        }
    }

    /// Top of the list in OBS first.
    async fn items(&self, scene: &str) -> Result<Vec<SceneItem>> {
        self.check_scene(scene).await?;
        let client = self.client()?;
        let mut items = answer(client.scene_items().list(scene.into())).await?;
        items.sort_by_key(|item| std::cmp::Reverse(item.index));
        Ok(items)
    }

    /// The same source twice in a scene would leave a doubt about which one to show.
    async fn item_id(&self, scene: &str, source: &str) -> Result<i64> {
        let items = self.items(scene).await?;
        let mut found = items.iter().filter(|item| item.source_name == source);
        match (found.next(), found.next()) {
            (Some(item), None) => Ok(item.id),
            (Some(_), Some(_)) => Err(PlatformError::Other(format!(
                "La fuente \"{source}\" está más de una vez en la escena \"{scene}\" de OBS. Deja solo una."
            ))),
            (None, _) => Err(PlatformError::SourceNotFound { scene: scene.into(), name: source.into() }),
        }
    }
}

#[async_trait]
impl Obs for ObsWebSocket {
    async fn connect(&self, config: &ObsConfig) -> Result<()> {
        let address = Address::from(config);
        let _turn = self.connecting.lock().await;
        if self.connected_to(&address) {
            return Ok(());
        }
        {
            // With other settings, the old connection must not keep answering.
            let mut connection = self.connection();
            connection.client = None;
            connection.failed.take_if(|(failed, _)| *failed != address);
        }
        match address.open().await {
            Ok(client) => {
                *self.connection() = Connection { client: Some((address, Arc::new(client))), failed: None };
                Ok(())
            }
            Err(error) => {
                self.connection().failed = Some((address, error.clone()));
                Err(error)
            }
        }
    }

    async fn reconnect(&self, config: &ObsConfig) -> Result<()> {
        if self.connection().failed == Some((config.into(), PlatformError::ObsPassword)) {
            return Err(PlatformError::ObsPassword);
        }
        self.connect(config).await
    }

    async fn is_connected(&self) -> bool {
        self.current_scene().await.is_ok()
    }

    async fn scenes(&self) -> Result<Vec<String>> {
        let client = self.client()?;
        let mut scenes = answer(client.scenes().list()).await?.scenes;
        // OBS counts from the bottom of its own list.
        scenes.sort_by_key(|scene| std::cmp::Reverse(scene.index));
        Ok(scenes.into_iter().map(|scene| scene.id.name).collect())
    }

    async fn current_scene(&self) -> Result<String> {
        let client = self.client()?;
        Ok(answer(client.scenes().current_program_scene()).await?.id.name)
    }

    async fn set_scene(&self, name: &str) -> Result<()> {
        self.check_scene(name).await?;
        let client = self.client()?;
        answer(client.scenes().set_current_program_scene(name)).await
    }

    async fn sources(&self, scene: &str) -> Result<Vec<String>> {
        Ok(self.items(scene).await?.into_iter().map(|item| item.source_name).collect())
    }

    async fn source_shown(&self, scene: &str, source: &str) -> Result<bool> {
        let id = self.item_id(scene, source).await?;
        let client = self.client()?;
        answer(client.scene_items().enabled(scene.into(), id)).await
    }

    async fn show_source(&self, scene: &str, source: &str, shown: bool) -> Result<()> {
        let id = self.item_id(scene, source).await?;
        let client = self.client()?;
        answer(client.scene_items().set_enabled(SetEnabled { scene: scene.into(), item_id: id, enabled: shown })).await
    }

    async fn monitors(&self) -> Result<Vec<ObsMonitor>> {
        let client = self.client()?;
        let monitors = answer(client.ui().list_monitors()).await?;
        Ok(monitors
            .into_iter()
            .map(|monitor| ObsMonitor {
                index: monitor.index,
                name: monitor.name,
                x: monitor.position.x,
                y: monitor.position.y,
            })
            .collect())
    }

    async fn open_projector(&self, scene: &str, monitor: u32) -> Result<()> {
        self.check_scene(scene).await?;
        let location = Some(Location::MonitorIndex(monitor as i32));
        let client = self.client()?;
        answer(client.ui().open_source_projector(OpenSourceProjector { source: scene.into(), location })).await
    }

    async fn virtual_camera(&self) -> Result<bool> {
        let client = self.client()?;
        answer(client.virtual_cam().status()).await
    }

    async fn window_capture(&self, source: &str) -> Result<Option<CaptureTarget>> {
        let client = self.client()?;
        let input = answer(client.inputs().settings::<Value>(source.into())).await?;
        Ok(capture_target(&input.kind, &input.settings))
    }

    async fn window_captures(&self, scene: &str) -> Result<Vec<(String, CaptureTarget)>> {
        let mut found: Vec<(String, CaptureTarget)> = vec![];
        for item in self.items(scene).await? {
            let name = item.source_name;
            // The same source may be twice in a scene.
            if item.input_kind.as_deref() != Some(WINDOW_CAPTURE) || found.iter().any(|(known, _)| *known == name) {
                continue;
            }
            if let Some(target) = self.window_capture(&name).await? {
                found.push((name, target));
            }
        }
        Ok(found)
    }
}

#[cfg(test)]
#[path = "obs_tests.rs"]
mod tests;
