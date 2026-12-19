//! Simulated OBS, Zoom, windows and screens, with failures on demand.

use std::future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum FaultKind {
    /// The action reports an error.
    Error,
    /// The action says it worked but changes nothing.
    NoEffect,
    /// The action never answers.
    Hang,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Fault {
    pub kind: FaultKind,
    /// Actions that still work before the one that fails.
    pub after: u32,
}

/// Every action that changes something, with the screens it touches.
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    pub what: &'static str,
    pub displays: Vec<u32>,
}

struct MockWindow {
    id: u64,
    title: &'static str,
    placement: Placement,
}

struct World {
    obs_connected: bool,
    scenes: Vec<String>,
    scene: String,
    displays: Vec<Display>,
    /// Front to back.
    windows: Vec<MockWindow>,
    in_meeting: bool,
    participants: Vec<Participant>,
    fault: Option<Fault>,
    changes: Vec<Change>,
}

/// What the simulator panel shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SimulatorState {
    pub obs_connected: bool,
    pub in_meeting: bool,
    pub tv_connected: bool,
    pub jw_open: bool,
    pub scene: String,
    pub on_tv: String,
    pub participants: Vec<Participant>,
    pub fault: Option<Fault>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorChange {
    ObsConnected { on: bool },
    InMeeting { on: bool },
    TvConnected { on: bool },
    JwOpen { on: bool },
    Camera { id: String, on: bool },
    Fault { fault: Option<Fault> },
}

pub struct MockSystem {
    world: Mutex<World>,
    delay: Duration,
}

const TV: u32 = 4;
const JW_WINDOW: u64 = 1;

fn jw_window() -> MockWindow {
    MockWindow { id: JW_WINDOW, title: "JW Library multimedia (simulado)", placement: full_screen(TV) }
}

pub fn simulated_display_id(index: u32) -> String {
    format!("simulado-{index}")
}

fn display(index: u32) -> Display {
    let names = ["Laptop", "Monitor AV", "Pantalla de arriba", "Extensor HDMI"];
    Display {
        index,
        id: simulated_display_id(index),
        name: format!("{} (simulado)", names[index as usize - 1]),
        x: (index as i32 - 1) * 1920,
        y: 0,
        width: 1920,
        height: 1080,
        primary: index == 1,
    }
}

fn full_screen(index: u32) -> Placement {
    let display = display(index);
    Placement { display: index, x: display.x, y: 0, width: 1920, height: 1080, maximized: true }
}

impl MockSystem {
    pub fn new(delay: Duration) -> Arc<Self> {
        let person = |id: &str, name: &str, video_on: bool| Participant {
            id: id.into(),
            name: name.into(),
            video_on,
            spotlighted: false,
        };
        let floating = |display_index: u32, x: i32| Placement {
            display: display_index,
            x: display(display_index).x + x,
            y: 80,
            width: 900,
            height: 700,
            maximized: false,
        };
        Arc::new(Self {
            delay,
            world: Mutex::new(World {
                obs_connected: true,
                scenes: ["Discursante", "Audio y video", "Lector", "Partes"].map(String::from).to_vec(),
                scene: "Discursante".into(),
                displays: (1..=4).map(display).collect(),
                windows: vec![
                    jw_window(),
                    MockWindow { id: 2, title: "Zoom segunda (simulado)", placement: full_screen(TV) },
                    MockWindow { id: 3, title: "Zoom principal (simulado)", placement: floating(1, 40) },
                    MockWindow { id: 4, title: "Participantes (simulado)", placement: floating(2, 900) },
                    MockWindow { id: 5, title: "Timer (simulado)", placement: full_screen(3) },
                ],
                in_meeting: true,
                participants: vec![
                    person("own", "Audio y Video (Yo)", true),
                    person("carlos", "Hno. Carlos Méndez", true),
                    person("ana", "Ana López (iPhone)", false),
                    person("ana2", "Ana López García", false),
                    person("jose", "JOSÉ RAMÍREZ", false),
                    person("maria", "Hna. María Torres", false),
                ],
                fault: None,
                changes: Vec::new(),
            }),
        })
    }

    pub fn platform(self: &Arc<Self>) -> Platform {
        Platform {
            obs: self.clone(),
            displays: self.clone(),
            displays_preview: None,
            windows: self.clone(),
            zoom: Some(self.clone()),
            updater: self.clone(),
            sources: Sources::SIMULATED,
        }
    }

    fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Every simulated change goes through here, so any of them can be made to fail.
    async fn change(
        &self,
        what: &'static str,
        displays: Vec<u32>,
        apply: impl FnOnce(&mut World) -> Result<()> + Send,
    ) -> Result<()> {
        let fault = {
            let mut world = self.world();
            world.changes.push(Change { what, displays });
            match world.fault {
                Some(Fault { kind, after: 0 }) => {
                    world.fault = None;
                    Some(kind)
                }
                Some(Fault { kind, after }) => {
                    world.fault = Some(Fault { kind, after: after - 1 });
                    None
                }
                None => None,
            }
        };
        tokio::time::sleep(self.delay).await;
        match fault {
            Some(FaultKind::Error) => Err(PlatformError::Other("Fallo simulado.".into())),
            Some(FaultKind::NoEffect) => Ok(()),
            Some(FaultKind::Hang) => future::pending().await,
            None => apply(&mut self.world()),
        }
    }

    pub fn simulator_state(&self) -> SimulatorState {
        let world = self.world();
        SimulatorState {
            obs_connected: world.obs_connected,
            in_meeting: world.in_meeting,
            tv_connected: world.displays.iter().any(|display| display.index == TV),
            jw_open: world.windows.iter().any(|window| window.id == JW_WINDOW),
            scene: world.scene.clone(),
            on_tv: world
                .windows
                .iter()
                .find(|window| window.placement.display == TV)
                .map_or_else(|| "Nada".into(), |window| window.title.to_string()),
            participants: world.participants.clone(),
            fault: world.fault,
        }
    }

    pub fn simulate(&self, change: SimulatorChange) {
        let mut world = self.world();
        match change {
            SimulatorChange::ObsConnected { on } => world.obs_connected = on,
            SimulatorChange::InMeeting { on } => world.in_meeting = on,
            SimulatorChange::TvConnected { on } => {
                world.displays.retain(|display| display.index != TV);
                if on {
                    world.displays.push(display(TV));
                }
            }
            SimulatorChange::JwOpen { on } => {
                world.windows.retain(|window| window.id != JW_WINDOW);
                if on {
                    world.windows.insert(0, jw_window());
                }
            }
            SimulatorChange::Camera { id, on } => {
                if let Some(participant) = world.participants.iter_mut().find(|participant| participant.id == id) {
                    participant.video_on = on;
                    // Zoom drops the spotlight of someone who turns the camera off.
                    participant.spotlighted &= on;
                }
            }
            SimulatorChange::Fault { fault } => world.fault = fault,
        }
    }

    #[cfg(test)]
    pub fn take_changes(&self) -> Vec<Change> {
        std::mem::take(&mut self.world().changes)
    }

    #[cfg(test)]
    pub fn spotlighted(&self) -> Vec<String> {
        self.world().participants.iter().filter(|person| person.spotlighted).map(|person| person.id.clone()).collect()
    }

    #[cfg(test)]
    pub fn main_zoom_placement(&self) -> Placement {
        self.world().windows.iter().find(|window| window.id == 3).unwrap().placement.clone()
    }
}

impl World {
    fn window_index(&self, window: &WindowRef) -> Result<usize> {
        self.windows
            .iter()
            .position(|candidate| candidate.id == window.id)
            .ok_or_else(|| PlatformError::WindowNotFound(window.title.clone()))
    }

    fn meeting(&self) -> Result<()> {
        if self.in_meeting {
            Ok(())
        } else {
            Err(PlatformError::NotInMeeting)
        }
    }

    fn set_spotlight(&mut self, id: &str, replace: bool) -> Result<()> {
        self.meeting()?;
        let person = self
            .participants
            .iter()
            .find(|person| person.id == id)
            .ok_or_else(|| PlatformError::ParticipantNotFound(id.into()))?;
        if !person.video_on {
            return Err(PlatformError::CameraOff(person.name.clone()));
        }
        for person in &mut self.participants {
            person.spotlighted = person.id == id || (person.spotlighted && !replace);
        }
        Ok(())
    }
}

#[async_trait]
impl Obs for MockSystem {
    async fn connect(&self, _config: &ObsConfig) -> Result<()> {
        if self.is_connected().await {
            Ok(())
        } else {
            Err(PlatformError::ObsDisconnected)
        }
    }

    async fn reconnect(&self, config: &ObsConfig) -> Result<()> {
        self.connect(config).await
    }

    async fn is_connected(&self) -> bool {
        self.world().obs_connected
    }

    async fn scenes(&self) -> Result<Vec<String>> {
        let world = self.world();
        if world.obs_connected {
            Ok(world.scenes.clone())
        } else {
            Err(PlatformError::ObsDisconnected)
        }
    }

    async fn current_scene(&self) -> Result<String> {
        let world = self.world();
        if world.obs_connected {
            Ok(world.scene.clone())
        } else {
            Err(PlatformError::ObsDisconnected)
        }
    }

    async fn set_scene(&self, name: &str) -> Result<()> {
        self.change("set_scene", vec![], |world| {
            if !world.obs_connected {
                return Err(PlatformError::ObsDisconnected);
            }
            if !world.scenes.iter().any(|scene| scene == name) {
                return Err(PlatformError::SceneNotFound(name.into()));
            }
            world.scene = name.into();
            Ok(())
        })
        .await
    }
}

#[async_trait]
impl Displays for MockSystem {
    async fn list(&self) -> Result<Vec<Display>> {
        Ok(self.world().displays.clone())
    }
}

#[async_trait]
impl WindowManager for MockSystem {
    async fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>> {
        Ok(self
            .world()
            .windows
            .iter()
            .find(|window| !pattern.title.is_empty() && window.title.contains(&pattern.title))
            .map(|window| WindowRef { id: window.id, title: window.title.into() }))
    }

    async fn placement(&self, window: &WindowRef) -> Result<Placement> {
        let world = self.world();
        Ok(world.windows[world.window_index(window)?].placement.clone())
    }

    async fn topmost_on(&self, display: &Display) -> Result<Option<WindowRef>> {
        Ok(self
            .world()
            .windows
            .iter()
            .find(|window| window.placement.display == display.index)
            .map(|window| WindowRef { id: window.id, title: window.title.into() }))
    }

    async fn raise(&self, window: &WindowRef) -> Result<()> {
        let touched = self.placement(window).await?.display;
        self.change("raise", vec![touched], |world| {
            let index = world.window_index(window)?;
            let raised = world.windows.remove(index);
            world.windows.insert(0, raised);
            Ok(())
        })
        .await
    }

    async fn move_to(&self, window: &WindowRef, display: &Display) -> Result<()> {
        let from = self.placement(window).await?.display;
        self.change("move_to", vec![from, display.index], |world| {
            let index = world.window_index(window)?;
            let mut moved = world.windows.remove(index);
            moved.placement = full_screen(display.index);
            world.windows.insert(0, moved);
            Ok(())
        })
        .await
    }

    async fn restore(&self, window: &WindowRef, placement: &Placement) -> Result<()> {
        let from = self.placement(window).await?.display;
        self.change("restore", vec![from, placement.display], |world| {
            let index = world.window_index(window)?;
            world.windows[index].placement = placement.clone();
            Ok(())
        })
        .await
    }
}

/// There is always an update. "Installing" it changes nothing.
#[async_trait]
impl Updater for MockSystem {
    async fn check(&self) -> Result<Option<String>> {
        self.change("check_update", vec![], |_| Ok(())).await?;
        Ok(Some("99.0.0".into()))
    }

    async fn download(&self) -> Result<()> {
        self.change("download_update", vec![], |_| Ok(())).await
    }

    async fn install(&self) -> Result<()> {
        self.change("install_update", vec![], |_| Ok(())).await
    }
}

#[async_trait]
impl ZoomController for MockSystem {
    async fn in_meeting(&self) -> Result<bool> {
        Ok(self.world().in_meeting)
    }

    async fn participants(&self) -> Result<Vec<Participant>> {
        let world = self.world();
        world.meeting()?;
        Ok(world.participants.clone())
    }

    async fn spotlight(&self, id: &str) -> Result<()> {
        self.change("spotlight", vec![], |world| world.set_spotlight(id, true)).await
    }

    async fn add_spotlight(&self, id: &str) -> Result<()> {
        self.change("add_spotlight", vec![], |world| world.set_spotlight(id, false)).await
    }

    async fn remove_spotlight(&self, id: &str) -> Result<()> {
        self.change("remove_spotlight", vec![], |world| {
            world.meeting()?;
            if let Some(person) = world.participants.iter_mut().find(|person| person.id == id) {
                person.spotlighted = false;
            }
            Ok(())
        })
        .await
    }
}
