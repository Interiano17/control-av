//! The real client against a small server that speaks like OBS.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpListener;
use tokio::task::JoinHandle;
use tokio_websockets::{CloseCode, Message, ServerBuilder};

use super::*;

const ID: &str = "00000000-0000-0000-0000-000000000000";

/// Id of a source in a scene, its name, and whether it is shown.
type FakeItem = (i64, &'static str, bool);

#[derive(Clone)]
struct FakeObs {
    version: &'static str,
    refuses_password: bool,
    /// Stops answering, as if OBS were frozen, after this many requests.
    answers: u32,
    attempts: Arc<AtomicU32>,
    scene: Arc<Mutex<String>>,
    /// Sources of the scene "Teles". The first one is at the bottom.
    items: Arc<Mutex<Vec<FakeItem>>>,
    /// What each request to open a projector asked for.
    projectors: Arc<Mutex<Vec<Value>>>,
    virtual_camera: Arc<AtomicBool>,
}

impl Default for FakeObs {
    fn default() -> Self {
        Self {
            version: "30.2.3",
            refuses_password: false,
            answers: u32::MAX,
            attempts: Arc::default(),
            scene: Arc::new(Mutex::new("Cámara".into())),
            items: Arc::new(Mutex::new(vec![
                (1, "JW", true),
                (2, "Zoom 2", false),
                (3, "Doble", true),
                (4, "Doble", true),
            ])),
            projectors: Arc::default(),
            virtual_camera: Arc::default(),
        }
    }
}

impl FakeObs {
    async fn start(&self) -> (ObsConfig, JoinHandle<()>) {
        self.start_on(0).await
    }

    async fn start_on(&self, port: u16) -> (ObsConfig, JoinHandle<()>) {
        let listener = TcpListener::bind(("127.0.0.1", port)).await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let fake = self.clone();
        // Aborting the task closes the port and the connection, like closing OBS.
        let task = tokio::spawn(async move {
            loop {
                let (stream, _) = listener.accept().await.unwrap();
                fake.attempts.fetch_add(1, Ordering::SeqCst);
                fake.serve(stream).await;
            }
        });
        (ObsConfig { port, password: "clave".into(), ..Default::default() }, task)
    }

    async fn serve(&self, stream: tokio::net::TcpStream) {
        let Ok((_, mut socket)) = ServerBuilder::new().accept(stream).await else { return };
        let auth = json!({ "challenge": "abc", "salt": "def" });
        let hello =
            json!({ "op": 0, "d": { "obsWebSocketVersion": "5.5.2", "rpcVersion": 1, "authentication": auth } });
        let _ = socket.send(Message::text(hello.to_string())).await;
        let mut answers = 0;
        while let Some(Ok(message)) = socket.next().await {
            let Some(text) = message.as_text() else { return };
            let message: Value = serde_json::from_str(text).unwrap();
            let reply = if message["op"] == 1 {
                assert!(message["d"]["authentication"].is_string());
                if self.refuses_password {
                    let code = CloseCode::try_from(4009).unwrap();
                    let _ = socket.send(Message::close(Some(code), "Authentication failed.")).await;
                    return;
                }
                json!({ "op": 2, "d": { "negotiatedRpcVersion": 1 } })
            } else {
                answers += 1;
                if answers > self.answers {
                    continue;
                }
                let request = &message["d"];
                let data = self.answer(request);
                json!({ "op": 7, "d": {
                    "requestType": request["requestType"],
                    "requestId": request["requestId"],
                    "requestStatus": { "result": true, "code": 100 },
                    "responseData": data,
                } })
            };
            let _ = socket.send(Message::text(reply.to_string())).await;
        }
    }

    fn answer(&self, request: &Value) -> Value {
        let mut scene = self.scene.lock().unwrap();
        match request["requestType"].as_str().unwrap() {
            "GetVersion" => json!({
                "obsVersion": self.version, "obsWebSocketVersion": "5.5.2", "rpcVersion": 1,
                "availableRequests": [], "supportedImageFormats": [], "platform": "test", "platformDescription": "test",
            }),
            "GetSceneList" => json!({
                "currentProgramSceneName": *scene, "currentProgramSceneUuid": ID,
                "currentPreviewSceneName": null, "currentPreviewSceneUuid": null,
                "scenes": [
                    { "sceneName": "Teles", "sceneUuid": ID, "sceneIndex": 0 },
                    { "sceneName": "Cámara", "sceneUuid": ID, "sceneIndex": 1 },
                ],
            }),
            "GetCurrentProgramScene" => json!({ "sceneName": *scene, "sceneUuid": ID }),
            "GetSceneItemList" => {
                assert_eq!(request["requestData"]["sceneName"], "Teles");
                let items = self.items.lock().unwrap();
                let items: Vec<Value> = items
                    .iter()
                    .enumerate()
                    .map(|(index, (id, source, _))| {
                        json!({
                            "sceneItemId": id, "sceneItemIndex": index, "sourceName": source,
                            "sourceType": "OBS_SOURCE_TYPE_INPUT", "inputKind": "window_capture", "isGroup": null,
                        })
                    })
                    .collect();
                json!({ "sceneItems": items })
            }
            "GetSceneItemEnabled" => {
                let id = request["requestData"]["sceneItemId"].as_i64().unwrap();
                let items = self.items.lock().unwrap();
                json!({ "sceneItemEnabled": items.iter().find(|item| item.0 == id).unwrap().2 })
            }
            "SetSceneItemEnabled" => {
                let data = &request["requestData"];
                let id = data["sceneItemId"].as_i64().unwrap();
                let mut items = self.items.lock().unwrap();
                items.iter_mut().find(|item| item.0 == id).unwrap().2 = data["sceneItemEnabled"].as_bool().unwrap();
                Value::Null
            }
            "GetVirtualCamStatus" => json!({ "outputActive": self.virtual_camera.load(Ordering::SeqCst) }),
            "GetMonitorList" => json!({ "monitors": [
                { "monitorName": "Laptop", "monitorIndex": 0, "monitorWidth": 1536, "monitorHeight": 864,
                  "monitorPositionX": 0, "monitorPositionY": 0 },
                { "monitorName": "Teles", "monitorIndex": 1, "monitorWidth": 1920, "monitorHeight": 1080,
                  "monitorPositionX": 0, "monitorPositionY": -1080 },
            ] }),
            "OpenSourceProjector" => {
                self.projectors.lock().unwrap().push(request["requestData"].clone());
                Value::Null
            }
            "GetInputSettings" => match request["requestData"]["inputName"].as_str().unwrap() {
                "Zoom 2" => json!({ "inputKind": "window_capture", "inputSettings": {
                    "window": "Zoom Reunión - Teles:ClaseReunion:Zoom.exe", "priority": 1, "method": 2,
                } }),
                _ => json!({ "inputKind": "dshow_input", "inputSettings": {} }),
            },
            "SetCurrentProgramScene" => {
                *scene = request["requestData"]["sceneName"].as_str().unwrap().into();
                Value::Null
            }
            other => panic!("unexpected request: {other}"),
        }
    }
}

#[tokio::test]
async fn lists_reads_and_changes_scenes() {
    let (config, _task) = FakeObs::default().start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();
    assert!(obs.is_connected().await);
    assert_eq!(obs.scenes().await.unwrap(), ["Cámara", "Teles"], "same order as the list in OBS");
    assert_eq!(obs.current_scene().await.unwrap(), "Cámara");
    obs.set_scene("Teles").await.unwrap();
    assert_eq!(obs.current_scene().await.unwrap(), "Teles");
    assert_eq!(obs.set_scene("Otra").await, Err(PlatformError::SceneNotFound("Otra".into())));
}

#[tokio::test]
async fn shows_and_hides_the_sources_of_a_scene() {
    let fake = FakeObs::default();
    let (config, _task) = fake.start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();
    assert_eq!(obs.sources("Teles").await.unwrap(), ["Doble", "Doble", "Zoom 2", "JW"], "top of the list first");
    assert!(obs.source_shown("Teles", "JW").await.unwrap());
    obs.show_source("Teles", "Zoom 2", true).await.unwrap();
    obs.show_source("Teles", "JW", false).await.unwrap();
    assert!(obs.source_shown("Teles", "Zoom 2").await.unwrap());
    assert!(!obs.source_shown("Teles", "JW").await.unwrap());
    assert_eq!(fake.items.lock().unwrap()[0], (1, "JW", false));

    let missing = PlatformError::SourceNotFound { scene: "Teles".into(), name: "Otra".into() };
    assert_eq!(obs.show_source("Teles", "Otra", true).await, Err(missing));
    let twice = obs.show_source("Teles", "Doble", false).await.unwrap_err().to_string();
    assert!(twice.contains("más de una vez"), "{twice}");
    assert_eq!(obs.sources("Otra").await, Err(PlatformError::SceneNotFound("Otra".into())));
    assert!(fake.items.lock().unwrap()[2].2, "nothing changed after a doubt");
}

#[tokio::test]
async fn opens_a_projector_on_the_monitor_it_is_given() {
    let fake = FakeObs::default();
    let (config, _task) = fake.start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();
    let monitors = obs.monitors().await.unwrap();
    let teles = ObsMonitor { index: 1, name: "Teles".into(), x: 0, y: -1080 };
    assert_eq!(monitors[1], teles);

    obs.open_projector("Teles", 1).await.unwrap();
    assert_eq!(obs.open_projector("Otra", 1).await, Err(PlatformError::SceneNotFound("Otra".into())));
    assert_eq!(*fake.projectors.lock().unwrap(), [json!({ "sourceName": "Teles", "monitorIndex": 1 })]);
}

#[tokio::test]
async fn reads_whether_the_virtual_camera_is_on() {
    let fake = FakeObs::default();
    let (config, _task) = fake.start().await;
    let obs = ObsWebSocket::default();
    assert_eq!(obs.virtual_camera().await, Err(PlatformError::ObsDisconnected));
    obs.connect(&config).await.unwrap();
    assert_eq!(obs.virtual_camera().await, Ok(false));
    fake.virtual_camera.store(true, Ordering::SeqCst);
    assert_eq!(obs.virtual_camera().await, Ok(true));
}

#[tokio::test]
async fn reads_which_window_a_capture_looks_for() {
    let (config, _task) = FakeObs::default().start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();
    let zoom = CaptureTarget { title: "Zoom Reunión - Teles".into(), program: "Zoom.exe".into(), by_title: true };
    assert_eq!(obs.window_capture("Zoom 2").await, Ok(Some(zoom.clone())));
    assert_eq!(obs.window_capture("Cámara").await, Ok(None));
    // The other sources of the scene are not window captures.
    assert_eq!(obs.window_captures("Teles").await, Ok(vec![("Zoom 2".to_string(), zoom)]));
}

#[test]
fn a_window_capture_is_read_as_obs_writes_it() {
    let read = |settings: Value| capture_target(WINDOW_CAPTURE, &settings);
    let target = |title: &str, program: &str, by_title| {
        Some(CaptureTarget { title: title.into(), program: program.into(), by_title })
    };
    assert_eq!(read(json!({ "window": "A#3A B#22:Clase:a.exe", "priority": 1 })), target("A: B#", "a.exe", true));
    // OBS leaves out what was never changed: the class decides.
    assert_eq!(read(json!({ "window": "Zoom:Clase:Zoom.exe" })), target("Zoom", "Zoom.exe", false));
    assert_eq!(read(json!({ "window": "Zoom:Clase:Zoom.exe", "priority": 2 })), target("Zoom", "Zoom.exe", false));
    assert_eq!(read(json!({})), target("", "", false), "no window chosen yet");
    assert_eq!(capture_target("game_capture", &json!({ "window": "Zoom:Clase:Zoom.exe" })), None);
}

#[tokio::test]
async fn closing_obs_is_noticed_and_opening_it_again_works() {
    let fake = FakeObs::default();
    let (config, task) = fake.start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();

    task.abort();
    let _ = task.await;
    assert!(!obs.is_connected().await);
    assert_eq!(obs.set_scene("Teles").await, Err(PlatformError::ObsDisconnected));
    assert_eq!(obs.reconnect(&config).await, Err(PlatformError::ObsDisconnected));

    let (config, _task) = fake.start_on(config.port).await;
    assert!(!obs.is_connected().await, "it only connects when asked");
    obs.reconnect(&config).await.unwrap();
    assert!(obs.is_connected().await);
}

#[tokio::test]
async fn a_rejected_password_is_not_tried_over_and_over() {
    let fake = FakeObs { refuses_password: true, ..Default::default() };
    let (mut config, _task) = fake.start().await;
    let obs = ObsWebSocket::default();
    for _ in 0..3 {
        assert_eq!(obs.reconnect(&config).await, Err(PlatformError::ObsPassword));
        assert_eq!(obs.current_scene().await, Err(PlatformError::ObsPassword), "the light says why");
    }
    assert_eq!(fake.attempts.load(Ordering::SeqCst), 1);
    // "Revisar sistema" does insist, and so do new settings.
    assert_eq!(obs.connect(&config).await, Err(PlatformError::ObsPassword));
    config.password = "otra".into();
    assert_eq!(obs.reconnect(&config).await, Err(PlatformError::ObsPassword));
    assert_eq!(fake.attempts.load(Ordering::SeqCst), 3);
}

#[tokio::test]
async fn an_old_obs_is_explained() {
    let (config, _task) = FakeObs { version: "30.0.2", ..Default::default() }.start().await;
    assert_eq!(ObsWebSocket::default().connect(&config).await, Err(PlatformError::ObsOutdated));
}

#[tokio::test]
async fn a_frozen_obs_does_not_freeze_the_app() {
    let (config, _task) = FakeObs { answers: 1, ..Default::default() }.start().await;
    let obs = ObsWebSocket::default();
    obs.connect(&config).await.unwrap();
    assert!(!obs.is_connected().await);
    assert!(
        matches!(obs.set_scene("Teles").await, Err(PlatformError::Other(message)) if message.contains("no respondió"))
    );
}

#[test]
fn addresses_are_understood_as_people_write_them() {
    let hosts = |host: &str| Address { host: host.into(), port: 1, password: String::new() }.hosts();
    assert_eq!(hosts("localhost"), ["127.0.0.1", "[::1]"]);
    assert_eq!(hosts("::1"), ["[::1]"]);
    assert_eq!(hosts("192.168.1.5"), ["192.168.1.5"]);
}

/// Against the OBS that is open on this computer. It changes the scene and puts it back.
/// `CONTROL_AV_OBS_PASSWORD=... CONTROL_AV_OBS_PORT=4455 cargo test --features real-equipment real_obs -- --ignored --nocapture`
#[tokio::test]
#[ignore = "needs OBS open with its WebSocket server on"]
async fn real_obs_changes_scenes() {
    let password = std::env::var("CONTROL_AV_OBS_PASSWORD").unwrap_or_default();
    let port = std::env::var("CONTROL_AV_OBS_PORT").map_or(4455, |port| port.parse().unwrap());
    let obs = ObsWebSocket::default();
    obs.connect(&ObsConfig { port, password, ..Default::default() }).await.unwrap();
    let (scenes, before) = (obs.scenes().await.unwrap(), obs.current_scene().await.unwrap());
    println!("scenes: {scenes:?}, current: {before}");
    for scene in scenes.iter().chain([&before]) {
        obs.set_scene(scene).await.unwrap();
        tokio::time::sleep(Duration::from_secs(1)).await;
        assert_eq!(&obs.current_scene().await.unwrap(), scene);
    }
}
