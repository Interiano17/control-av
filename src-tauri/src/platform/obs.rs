//! Real OBS, through its built-in WebSocket server. Works the same on Linux and Windows.

use std::future::Future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use obws::client::{Client, ConnectConfig, HandshakeError, DEFAULT_BROADCAST_CAPACITY};
use obws::error::Error;
use obws::requests::EventSubscription;
use obws::responses::{StatusCode, WebSocketCloseCode};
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
    /// Settings OBS already refused. Trying again would only fill OBS with warnings.
    rejected: Option<Address>,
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
        eprintln!("obs: {error}");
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
        connection.client.as_ref().map(|(_, client)| client.clone()).ok_or(PlatformError::ObsDisconnected)
    }

    fn connected_to(&self, address: &Address) -> bool {
        self.client().is_ok() && self.connection().client.as_ref().is_some_and(|(current, _)| current == address)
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
        // With other settings, the old connection must not keep answering.
        *self.connection() = Connection::default();
        match address.open().await {
            Ok(client) => {
                self.connection().client = Some((address, Arc::new(client)));
                Ok(())
            }
            Err(error) => {
                if error == PlatformError::ObsPassword {
                    self.connection().rejected = Some(address);
                }
                Err(error)
            }
        }
    }

    async fn reconnect(&self, config: &ObsConfig) -> Result<()> {
        if self.connection().rejected.as_ref() == Some(&Address::from(config)) {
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
        // Asking first gives a clear message, and avoids guessing what each OBS error means.
        if !self.scenes().await?.iter().any(|scene| scene == name) {
            return Err(PlatformError::SceneNotFound(name.into()));
        }
        let client = self.client()?;
        answer(client.scenes().set_current_program_scene(name)).await
    }
}

#[cfg(test)]
#[path = "obs_tests.rs"]
mod tests;
