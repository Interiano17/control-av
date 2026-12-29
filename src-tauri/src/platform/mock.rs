//! Simulated OBS, Zoom, windows and screens, with failures on demand.

use std::future;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::desk::{self, Area, Desk, Hands, Kept, MediaWindow, OpenWindow};
use super::zoom_menu::{self, MenuAction};
use super::zoom_panel::{self, Kind, Node};
use super::zoom_search::{self, Memory, Panel};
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

/// A source in a scene, shown or hidden.
struct Item {
    scene: String,
    source: String,
    shown: bool,
}

struct World {
    obs_connected: bool,
    virtual_camera: bool,
    scenes: Vec<String>,
    scene: String,
    items: Vec<Item>,
    /// Window captures and the window each one looks for.
    captures: Vec<(String, CaptureTarget)>,
    /// Scene of the projector, while it is open.
    projected: Option<String>,
    desk: Desk,
    kept: Kept,
    in_meeting: bool,
    participants: Vec<Participant>,
    /// Who left the meeting and may come back.
    away: Vec<Participant>,
    /// How many rows of the panel are in sight. The rest are not read, as in the real one.
    in_sight: usize,
    /// The first row in sight.
    first_row: usize,
    /// Whether the wheel moves the list.
    wheel_works: bool,
    /// Who is spotlighted, in the order it happened.
    spotlights: Vec<String>,
    /// Whether the second window gets its own title back when a spotlight changes.
    title_taken_back: bool,
    fault: Option<Fault>,
    changes: Vec<Change>,
}

/// What the simulator panel shows.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SimulatorState {
    pub obs_connected: bool,
    pub virtual_camera: bool,
    pub in_meeting: bool,
    pub tv_connected: bool,
    pub jw_open: bool,
    pub second_window_open: bool,
    pub projector_open: bool,
    pub scene: String,
    pub on_tv: String,
    pub participants: Vec<Participant>,
    pub away: Vec<Participant>,
    /// Ids of the participants that are spotlighted.
    pub spotlighted: Vec<String>,
    pub fault: Option<Fault>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SimulatorChange {
    ObsConnected {
        on: bool,
    },
    VirtualCamera {
        on: bool,
    },
    InMeeting {
        on: bool,
    },
    TvConnected {
        on: bool,
    },
    JwOpen {
        on: bool,
    },
    SecondWindowOpen {
        on: bool,
    },
    ProjectorOpen {
        on: bool,
    },
    Camera {
        id: String,
        on: bool,
    },
    /// Somebody leaves the meeting or comes back.
    Present {
        id: String,
        on: bool,
    },
    Fault {
        fault: Option<Fault>,
    },
}

pub struct MockSystem {
    world: Mutex<World>,
    delay: Duration,
}

const TV: u32 = 4;
const JW_WINDOW: u64 = 1;
const SECOND_WINDOW: u64 = 2;
const MAIN_WINDOW: u64 = 3;
const PANEL_WINDOW: u64 = 4;
const PROJECTOR_WINDOW: u64 = 6;
const JW_MAIN_WINDOW: u64 = 7;
pub const SIMULATED_JW: &str = "JW Library (simulado)";
/// The same one for both windows of JW Library, as in the real one.
pub const SIMULATED_JW_CLASS: &str = "MarcoSimulado";
pub const SIMULATED_JW_MEDIA_TITLE: &str = "JW Library (simulado) - Teles";
pub const SIMULATED_IMAGE_SCENE: &str = "Audio y video";
pub const SIMULATED_ZOOM: &str = "Zoom (simulado)";
pub const SIMULATED_OBS: &str = "OBS (simulado)";
pub const SIMULATED_PROJECTOR_SCENE: &str = "Teles";
pub const SIMULATED_JW_SOURCE: &str = "JW Library (captura)";
pub const SIMULATED_SPEAKER_SOURCE: &str = "Zoom segunda (captura)";
pub const SIMULATED_ASSIGNMENT_SOURCE: &str = "Zoom principal (captura)";
/// The same one for both meeting windows, as in the real Zoom.
pub const SIMULATED_MEETING_CLASS: &str = "ReunionSimulada";
/// Only the main window owns one of these.
pub const SIMULATED_TOOLBAR_CLASS: &str = "BarraSimulada";
/// Border of a maximized window that falls on the next screen.
const OVERHANG: i32 = 8;

fn jw_window() -> OpenWindow {
    store_app(full_screen(JW_WINDOW, SIMULATED_JW, SIMULATED_JW, TV))
}

/// A frame with the window of the app inside, and the same title in both.
pub fn store_app(window: OpenWindow) -> OpenWindow {
    let inner = Some(WindowRef { id: window.id + 100, title: window.title.clone() });
    OpenWindow { class_name: SIMULATED_JW_CLASS.into(), inner, ..window }
}

fn second_window() -> OpenWindow {
    meeting(full_screen(SECOND_WINDOW, "Zoom segunda (simulado)", SIMULATED_ZOOM, TV))
}

fn meeting(window: OpenWindow) -> OpenWindow {
    OpenWindow { class_name: SIMULATED_MEETING_CLASS.into(), ..window }
}

/// A full screen projector of OBS: no borders, exactly the screen, always on top.
fn projector_window(scene: &str, on: &Display) -> OpenWindow {
    let title = format!("Proyector - Fuente: {scene}");
    OpenWindow { topmost: true, ..floating(PROJECTOR_WINDOW, &title, SIMULATED_OBS, on.area()) }
}

pub fn simulated_display_id(index: u32) -> String {
    format!("simulado-{index}")
}

pub fn display(index: u32) -> Display {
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

pub fn floating(id: u64, title: &str, program: &str, area: Area) -> OpenWindow {
    OpenWindow {
        id,
        title: title.into(),
        program: program.into(),
        class_name: "Simulada".into(),
        owner: 0,
        root: id,
        frame: area,
        bounds: area,
        normal: area,
        maximized: false,
        minimized: false,
        topmost: false,
        overlay: false,
        own: false,
        inner: None,
    }
}

pub fn full_screen(id: u64, title: &str, program: &str, on: u32) -> OpenWindow {
    let area = display(on).area();
    let normal = Area { x: area.x + 100, y: area.y + 100, width: 800, height: 600 };
    OpenWindow { frame: area.grown(OVERHANG), maximized: true, ..floating(id, title, program, normal) }
}

/// Windows without Windows: the same effects on a list in memory.
impl Hands for Desk {
    fn look(&self) -> Result<Desk> {
        Ok(self.clone())
    }

    fn wait_until_ready(&self, _window: &WindowRef) -> Result<()> {
        Ok(())
    }

    fn still_wanted(&self) -> Result<()> {
        Ok(())
    }

    fn set_topmost(&mut self, id: u64, on: bool) -> Result<()> {
        let mut window = self.windows.remove(self.position(id)?);
        window.topmost = on;
        let front = if on { 0 } else { self.windows.iter().take_while(|window| window.topmost).count() };
        self.windows.insert(front, window);
        Ok(())
    }

    fn place(&mut self, id: u64, area: Area) -> Result<()> {
        self.set_frame(id, area)
    }

    fn maximize(&mut self, id: u64) -> Result<()> {
        let index = self.position(id)?;
        let home = self.home(self.windows[index].bounds).map(Display::area);
        let window = &mut self.windows[index];
        window.frame = home.unwrap_or(window.bounds).grown(OVERHANG);
        window.maximized = true;
        // It also takes the focus, which puts it in front.
        let topmost = window.topmost;
        self.set_topmost(id, topmost)
    }

    fn set_frame(&mut self, id: u64, frame: Area) -> Result<()> {
        let index = self.position(id)?;
        let window = &mut self.windows[index];
        (window.frame, window.bounds, window.normal) = (frame, frame, frame);
        (window.maximized, window.minimized) = (false, false);
        Ok(())
    }

    fn set_title(&mut self, id: u64, title: &str) -> Result<()> {
        if let Some(inner) = self.windows.iter_mut().filter_map(|window| window.inner.as_mut()).find(|it| it.id == id) {
            inner.title = title.into();
            return Ok(());
        }
        let index = self.position(id)?;
        self.windows[index].title = title.into();
        Ok(())
    }

    fn close(&mut self, id: u64) -> Result<()> {
        self.windows.remove(self.position(id)?);
        Ok(())
    }
}

impl Desk {
    fn position(&self, id: u64) -> Result<usize> {
        self.windows
            .iter()
            .position(|window| window.id == id)
            .ok_or_else(|| PlatformError::WindowNotFound(String::new()))
    }
}

impl MockSystem {
    pub fn new(delay: Duration) -> Arc<Self> {
        let person = |id: &str, name: &str, video_on: bool| Participant {
            id: id.into(),
            name: name.into(),
            me: id == "own",
            video_on,
            doubt: None,
        };
        let on = |index: u32, x: i32| Area { x: display(index).x + x, y: 80, width: 900, height: 700 };
        let item =
            |source: &str, shown: bool| Item { scene: SIMULATED_PROJECTOR_SCENE.into(), source: source.into(), shown };
        let capture =
            |title: &str, program: &str| CaptureTarget { title: title.into(), program: program.into(), by_title: true };
        Arc::new(Self {
            delay,
            world: Mutex::new(World {
                obs_connected: true,
                virtual_camera: true,
                scenes: ["Discursante", SIMULATED_IMAGE_SCENE, "Lector", "Partes", SIMULATED_PROJECTOR_SCENE]
                    .map(String::from)
                    .to_vec(),
                scene: "Discursante".into(),
                items: vec![
                    item(SIMULATED_JW_SOURCE, true),
                    item(SIMULATED_SPEAKER_SOURCE, false),
                    item(SIMULATED_ASSIGNMENT_SOURCE, false),
                    Item { scene: SIMULATED_IMAGE_SCENE.into(), ..item(SIMULATED_JW_SOURCE, true) },
                ],
                captures: vec![
                    (SIMULATED_JW_SOURCE.into(), capture(SIMULATED_JW_MEDIA_TITLE, SIMULATED_JW)),
                    (SIMULATED_SPEAKER_SOURCE.into(), capture("Zoom segunda (simulado) - Teles", SIMULATED_ZOOM)),
                    (SIMULATED_ASSIGNMENT_SOURCE.into(), capture("Zoom principal (simulado)", SIMULATED_ZOOM)),
                ],
                projected: Some(SIMULATED_PROJECTOR_SCENE.into()),
                desk: Desk {
                    displays: (1..=4).map(display).collect(),
                    windows: vec![
                        projector_window(SIMULATED_PROJECTOR_SCENE, &display(TV)),
                        jw_window(),
                        second_window(),
                        meeting(floating(MAIN_WINDOW, "Zoom principal (simulado)", SIMULATED_ZOOM, on(1, 40))),
                        floating(PANEL_WINDOW, "Participantes (simulado)", SIMULATED_ZOOM, on(2, 900)),
                        store_app(floating(JW_MAIN_WINDOW, SIMULATED_JW, SIMULATED_JW, on(2, 40))),
                        full_screen(5, "Timer (simulado)", "Timer (simulado)", 3),
                    ],
                    owned: vec![(MAIN_WINDOW, SIMULATED_TOOLBAR_CLASS.into())],
                },
                kept: Kept::default(),
                in_meeting: true,
                participants: vec![
                    person("own", "Audio y Video (Yo)", true),
                    person("carlos", "Hno. Carlos Méndez", true),
                    person("ana", "Ana López (iPhone)", false),
                    person("ana2", "Ana López García", false),
                    person("jose", "JOSÉ RAMÍREZ", false),
                    person("maria", "Hna. María Torres", false),
                ],
                away: vec![],
                in_sight: usize::MAX,
                first_row: 0,
                wheel_works: true,
                spotlights: vec![],
                title_taken_back: false,
                fault: None,
                changes: Vec::new(),
            }),
        })
    }

    pub fn platform(self: &Arc<Self>) -> Platform {
        Platform {
            obs: self.clone(),
            displays: self.clone(),
            windows: self.clone(),
            zoom: Some(self.clone()),
            updater: self.clone(),
            shortcuts: None,
            sources: Sources::SIMULATED,
            trial: false,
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
            virtual_camera: world.virtual_camera,
            in_meeting: world.in_meeting,
            tv_connected: world.desk.displays.iter().any(|display| display.index == TV),
            jw_open: world.desk.windows.iter().any(|window| window.id == JW_WINDOW),
            second_window_open: world.desk.windows.iter().any(|window| window.id == SECOND_WINDOW),
            projector_open: world.projector().is_some(),
            scene: world.scene.clone(),
            on_tv: world.on_tv(),
            participants: world.participants.clone(),
            away: world.away.clone(),
            spotlighted: world.spotlights.clone(),
            fault: world.fault,
        }
    }

    pub fn simulate(&self, change: SimulatorChange) {
        let mut world = self.world();
        match change {
            SimulatorChange::ObsConnected { on } => world.obs_connected = on,
            SimulatorChange::VirtualCamera { on } => world.virtual_camera = on,
            SimulatorChange::InMeeting { on } => world.in_meeting = on,
            SimulatorChange::TvConnected { on } => {
                world.desk.displays.retain(|display| display.index != TV);
                if on {
                    world.desk.displays.push(display(TV));
                }
            }
            SimulatorChange::JwOpen { on } => {
                world.desk.windows.retain(|window| window.id != JW_WINDOW);
                if on {
                    world.desk.windows.insert(0, jw_window());
                }
            }
            SimulatorChange::ProjectorOpen { on } => {
                world.desk.windows.retain(|window| window.id != PROJECTOR_WINDOW);
                world.projected = None;
                let tv = world.desk.displays.iter().find(|display| display.index == TV).cloned();
                if let Some(tv) = tv.filter(|_| on) {
                    world.desk.windows.insert(0, projector_window(SIMULATED_PROJECTOR_SCENE, &tv));
                    world.projected = Some(SIMULATED_PROJECTOR_SCENE.into());
                }
            }
            SimulatorChange::SecondWindowOpen { on } => {
                world.desk.windows.retain(|window| window.id != SECOND_WINDOW);
                if on {
                    // With its first title, like the real one, and behind JW Library.
                    world.desk.windows.push(second_window());
                }
            }
            SimulatorChange::Camera { id, on } => {
                if let Some(participant) = world.participants.iter_mut().find(|participant| participant.id == id) {
                    participant.video_on = on;
                    // The simulated Zoom drops the spotlight of someone who turns the camera off.
                    // Whether the real one does is still unknown.
                    if !on {
                        world.spotlights.retain(|spotlighted| *spotlighted != id);
                    }
                }
            }
            SimulatorChange::Present { id, on } => {
                let World { participants, away, spotlights, .. } = &mut *world;
                let (from, to) = if on { (away, participants) } else { (participants, away) };
                if let Some(index) = from.iter().position(|person| person.id == id) {
                    to.push(from.remove(index));
                    spotlights.retain(|spotlighted| *spotlighted != id);
                }
            }
            SimulatorChange::Fault { fault } => world.fault = fault,
        }
    }

    #[cfg(test)]
    pub fn take_changes(&self) -> Vec<Change> {
        std::mem::take(&mut self.world().changes)
    }

    /// As the app leaves the windows for the TVs a moment after they open.
    #[cfg(test)]
    pub fn name_windows(&self, config: &crate::config::WindowsConfig) {
        let mut world = self.world();
        for window in &mut world.desk.windows {
            let title = match window.id {
                SECOND_WINDOW => config.zoom_second_title.trim(),
                JW_WINDOW => config.jw_media_title.trim(),
                _ => continue,
            };
            if !title.is_empty() {
                window.title = title.into();
                window.inner.iter_mut().for_each(|inner| inner.title = title.into());
            }
        }
    }

    #[cfg(test)]
    pub fn minimize(&self, title: &str, on: bool) {
        self.world().desk.windows.iter_mut().find(|window| window.title == title).unwrap().minimized = on;
    }

    /// Another window, like a second projector somewhere.
    #[cfg(test)]
    pub fn open_window(&self, window: OpenWindow) {
        self.world().desk.windows.insert(0, window);
    }

    /// Minimized, a real one loses its program and the window inside.
    #[cfg(test)]
    pub fn edit_main_jw(&self, edit: impl FnOnce(&mut OpenWindow)) {
        edit(self.world().desk.windows.iter_mut().find(|window| window.id == JW_MAIN_WINDOW).unwrap());
    }

    /// The capture of a source, to choose another window in it.
    #[cfg(test)]
    pub fn edit_capture(&self, source: &str, edit: impl FnOnce(&mut CaptureTarget)) {
        edit(&mut self.world().captures.iter_mut().find(|(name, _)| name == source).unwrap().1);
    }

    /// A source in another scene, like one more capture of JW Library.
    #[cfg(test)]
    pub fn add_capture(&self, scene: &str, source: &str, target: CaptureTarget) {
        let mut world = self.world();
        world.items.push(Item { scene: scene.into(), source: source.into(), shown: true });
        world.captures.push((source.into(), target));
    }

    /// Puts the participants panel somewhere else, or minimizes it.
    #[cfg(test)]
    pub fn move_panel(&self, area: Area, minimized: bool) {
        let mut world = self.world();
        if let Some(panel) = world.desk.windows.iter_mut().find(|window| window.id == PANEL_WINDOW) {
            (panel.frame, panel.bounds, panel.normal, panel.minimized) = (area, area, area, minimized);
        }
    }

    #[cfg(test)]
    pub fn set_participants(&self, participants: Vec<Participant>) {
        self.world().participants = participants;
    }

    #[cfg(test)]
    pub fn set_in_sight(&self, rows: usize) {
        self.world().in_sight = rows;
    }

    /// The wheel stops moving the list.
    #[cfg(test)]
    pub fn break_wheel(&self) {
        self.world().wheel_works = false;
    }

    /// From now on, each change of spotlight gives the second window the title it had when it opened.
    #[cfg(test)]
    pub fn take_title_back(&self) {
        self.world().title_taken_back = true;
    }

    /// The first row in sight in the panel.
    #[cfg(test)]
    pub fn first_row(&self) -> usize {
        self.world().first_row
    }

    #[cfg(test)]
    pub fn spotlighted(&self) -> Vec<String> {
        self.world().spotlights.clone()
    }

    #[cfg(test)]
    pub fn main_zoom_placement(&self) -> Placement {
        let world = self.world();
        world.desk.placement(&WindowRef { id: MAIN_WINDOW, title: String::new() }, &world.kept).unwrap()
    }
}

impl World {
    fn obs(&self) -> Result<()> {
        if self.obs_connected {
            Ok(())
        } else {
            Err(PlatformError::ObsDisconnected)
        }
    }

    /// The scene being projected, while its window is still there.
    fn projector(&self) -> Option<&String> {
        self.projected.as_ref().filter(|_| self.desk.windows.iter().any(|window| window.id == PROJECTOR_WINDOW))
    }

    /// What people see on the TVs, described for the simulator panel and the tests.
    fn on_tv(&self) -> String {
        let Some(shown) = self.desk.shown_on(display(TV).area()) else { return "Nada".into() };
        match self.projector().filter(|_| shown.id == PROJECTOR_WINDOW) {
            Some(scene) => {
                let sources: Vec<&str> = self
                    .items
                    .iter()
                    .filter(|item| &item.scene == scene && item.shown)
                    .map(|item| item.source.as_str())
                    .collect();
                format!("Proyector: {}", if sources.is_empty() { "nada".into() } else { sources.join(", ") })
            }
            None => shown.title.clone(),
        }
    }

    fn item(&mut self, scene: &str, source: &str) -> Result<&mut Item> {
        self.obs()?;
        if !self.scenes.iter().any(|known| known == scene) {
            return Err(PlatformError::SceneNotFound(scene.into()));
        }
        let mut found = self.items.iter_mut().filter(|item| item.scene == scene && item.source == source);
        match (found.next(), found.next()) {
            (Some(item), None) => Ok(item),
            (Some(_), Some(_)) => Err(PlatformError::Other(format!("La fuente \"{source}\" está repetida."))),
            (None, _) => Err(PlatformError::SourceNotFound { scene: scene.into(), name: source.into() }),
        }
    }

    /// OBS lists the screens in its own order.
    fn monitors(&self) -> Vec<ObsMonitor> {
        let screens = self.desk.displays.iter().rev();
        screens
            .enumerate()
            .map(|(index, screen)| ObsMonitor {
                index: index as u32,
                name: screen.name.clone(),
                x: screen.x,
                y: screen.y,
            })
            .collect()
    }

    fn meeting(&self) -> Result<()> {
        if self.in_meeting {
            Ok(())
        } else {
            Err(PlatformError::NotInMeeting)
        }
    }

    /// The menu that Zoom shows for a person, with the texts of the readings in `docs/diagnostico/`.
    /// "Quitar" is in it, as in the real one, and it takes the person out of the meeting.
    fn menu_of(&self, person: &Participant) -> Node {
        let mut options = vec!["Anclar en la primera pantalla", "Anclar en la segunda pantalla"];
        if self.spotlights.contains(&person.id) {
            options.push("Quitar destacado");
        } else if person.video_on && self.spotlights.is_empty() {
            options.push("Destacar para todos");
        } else if person.video_on {
            options.extend(["Añadir destacado", "Reemplazar destacado"]);
        }
        if !person.me {
            options.extend(["Hacer anfitrión", "Poner en la sala de espera", "Quitar"]);
        }
        options.push("Cambiar nombre");
        let item = |name: &str| Node { kind: Kind::MenuItem, name: name.into(), enabled: true, children: vec![] };
        Node {
            kind: Kind::Other,
            name: String::new(),
            enabled: true,
            children: options.into_iter().map(item).collect(),
        }
    }

    /// What Zoom does when an option of the menu of `id` is chosen.
    fn choose(&mut self, id: &str, option: &str) -> Result<()> {
        match option {
            "Destacar para todos" | "Reemplazar destacado" => self.spotlights = vec![id.into()],
            "Añadir destacado" => self.spotlights.push(id.into()),
            "Quitar destacado" => self.spotlights.retain(|spotlighted| spotlighted != id),
            "Quitar" => {
                self.participants.retain(|person| person.id != id);
                self.spotlights.retain(|spotlighted| spotlighted != id);
            }
            _ => return Err(PlatformError::Other(format!("El Zoom simulado no sabe hacer «{option}»."))),
        }
        if self.title_taken_back {
            if let Some(second) = self.desk.windows.iter_mut().find(|window| window.id == SECOND_WINDOW) {
                second.title = second_window().title;
            }
        }
        Ok(())
    }

    fn list(&self) -> ParticipantList {
        let people = self.participants.iter().skip(self.first_row).take(self.in_sight).cloned().collect();
        ParticipantList { people, total: Some(self.participants.len()), unsure: false }
    }

    fn participant(&self, id: &str) -> Result<Participant> {
        self.meeting()?;
        let person = self.participants.iter().find(|person| person.id == id);
        person.cloned().ok_or_else(|| PlatformError::ParticipantNotFound(id.into()))
    }
}

/// The simulated panel, with a row per notch.
struct MockPanel<'a> {
    system: &'a MockSystem,
    config: &'a Config,
}

#[async_trait]
impl Panel for MockPanel<'_> {
    async fn view(&self) -> Result<ParticipantList> {
        self.system.participants(self.config).await
    }

    async fn wheel(&self, notches: i32) -> Result<()> {
        tokio::time::sleep(self.system.delay).await;
        let mut world = self.system.world();
        if world.wheel_works {
            let last = world.participants.len().saturating_sub(world.in_sight);
            world.first_row = world.first_row.saturating_add_signed(notches as isize).min(last);
        }
        Ok(())
    }
}

impl MockSystem {
    /// The same checks as the real one before using a menu: the panel is where it may be used, and
    /// there is no doubt about the person.
    async fn person_to_act_on(&self, config: &Config, id: &str) -> Result<Participant> {
        let list = ZoomController::search(self, config, &Wanted::Person(id.into())).await?;
        zoom_panel::person_to_act_on(list, id)
    }

    async fn act_on(&self, config: &Config, id: &str, action: MenuAction, what: &'static str) -> Result<()> {
        let person = self.person_to_act_on(config, id).await?;
        let texts = &config.zoom;
        self.change(what, vec![], |world| {
            let person = world.participant(&person.id)?;
            let menu = world.menu_of(&person);
            match zoom_menu::choose(&menu, action, texts, &person)? {
                Some(option) => world.choose(&person.id, &option),
                None => Ok(()),
            }
        })
        .await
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

    async fn sources(&self, scene: &str) -> Result<Vec<String>> {
        let world = self.world();
        world.obs()?;
        if !world.scenes.iter().any(|known| known == scene) {
            return Err(PlatformError::SceneNotFound(scene.into()));
        }
        Ok(world.items.iter().filter(|item| item.scene == scene).map(|item| item.source.clone()).collect())
    }

    async fn source_shown(&self, scene: &str, source: &str) -> Result<bool> {
        Ok(self.world().item(scene, source)?.shown)
    }

    async fn show_source(&self, scene: &str, source: &str, shown: bool) -> Result<()> {
        self.change("show_source", vec![], |world| {
            world.item(scene, source)?.shown = shown;
            Ok(())
        })
        .await
    }

    async fn monitors(&self) -> Result<Vec<ObsMonitor>> {
        let world = self.world();
        world.obs()?;
        Ok(world.monitors())
    }

    async fn open_projector(&self, scene: &str, monitor: u32) -> Result<()> {
        let screen = {
            let world = self.world();
            let monitor = world.monitors().into_iter().find(|known| known.index == monitor);
            monitor.and_then(|monitor| {
                world.desk.displays.iter().find(|screen| (screen.x, screen.y) == (monitor.x, monitor.y)).cloned()
            })
        };
        let touched = screen.iter().map(|screen| screen.index).collect();
        self.change("open_projector", touched, |world| {
            world.obs()?;
            if !world.scenes.iter().any(|known| known == scene) {
                return Err(PlatformError::SceneNotFound(scene.into()));
            }
            let screen = screen.ok_or_else(|| PlatformError::Other("OBS no tiene esa pantalla.".into()))?;
            // "Limitar un proyector de pantalla completa por pantalla": the one before is closed.
            world.desk.windows.retain(|window| window.id != PROJECTOR_WINDOW);
            world.desk.windows.insert(0, projector_window(scene, &screen));
            world.projected = Some(scene.into());
            Ok(())
        })
        .await
    }

    async fn virtual_camera(&self) -> Result<bool> {
        let world = self.world();
        world.obs()?;
        Ok(world.virtual_camera)
    }

    async fn window_capture(&self, source: &str) -> Result<Option<CaptureTarget>> {
        let world = self.world();
        world.obs()?;
        if let Some((_, target)) = world.captures.iter().find(|(name, _)| name == source) {
            return Ok(Some(target.clone()));
        }
        if world.items.iter().any(|item| item.source == source) {
            return Ok(None);
        }
        Err(PlatformError::Other(format!("OBS no tiene una fuente llamada \"{source}\".")))
    }

    async fn window_captures(&self, scene: &str) -> Result<Vec<(String, CaptureTarget)>> {
        let world = self.world();
        world.obs()?;
        let here = |name: &str| world.items.iter().any(|item| item.scene == scene && item.source == name);
        Ok(world.captures.iter().filter(|(name, _)| here(name)).cloned().collect())
    }
}

#[async_trait]
impl Displays for MockSystem {
    async fn list(&self) -> Result<Vec<Display>> {
        Ok(self.world().desk.displays.clone())
    }
}

#[async_trait]
impl WindowManager for MockSystem {
    async fn list(&self) -> Result<Vec<WindowInfo>> {
        Ok(self.world().desk.choices())
    }

    async fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>> {
        self.world().desk.find(pattern)
    }

    async fn find_all(&self, pattern: &WindowPattern) -> Result<Vec<WindowRef>> {
        Ok(self.world().desk.find_all(pattern))
    }

    async fn find_media(&self, pattern: &WindowPattern, title: &str, tv: &Display) -> Result<Option<MediaWindow>> {
        self.world().desk.find_media(pattern, title, tv)
    }

    async fn placement(&self, window: &WindowRef) -> Result<Placement> {
        let world = self.world();
        world.desk.placement(window, &world.kept)
    }

    async fn topmost_on(&self, display: &Display) -> Result<Option<WindowRef>> {
        Ok(self.world().desk.shown_on(display.area()).map(WindowRef::from))
    }

    async fn raise(&self, window: &WindowRef, guard: &TimerGuard) -> Result<()> {
        let touched = self.placement(window).await?.display;
        self.change("raise", vec![touched], |world| desk::raise(&mut world.desk, guard, &world.kept, window)).await
    }

    async fn move_to(&self, window: &WindowRef, display: &Display, guard: &TimerGuard) -> Result<()> {
        let from = self.placement(window).await?.display;
        self.change("move_to", vec![from, display.index], |world| {
            desk::move_to(&mut world.desk, guard, &world.kept, window, display)
        })
        .await
    }

    async fn restore(&self, window: &WindowRef, placement: &Placement, guard: &TimerGuard) -> Result<()> {
        let from = self.placement(window).await?.display;
        self.change("restore", vec![from, placement.display], |world| {
            desk::restore(&mut world.desk, guard, &world.kept, window, placement)
        })
        .await
    }

    async fn rename(&self, window: &WindowRef, title: &str, guard: &TimerGuard) -> Result<()> {
        // A minimized window is on no screen, and its title can still change.
        let touched = self.placement(window).await.ok().map(|placement| placement.display);
        self.change("rename", touched.into_iter().collect(), |world| {
            desk::rename(&mut world.desk, guard, window, title)
        })
        .await
    }

    async fn close_projector(
        &self,
        window: &WindowRef,
        pattern: &WindowPattern,
        display: &Display,
        guard: &TimerGuard,
    ) -> Result<()> {
        let touched = self.placement(window).await.ok().map(|placement| placement.display);
        self.change("close_projector", touched.into_iter().collect(), |world| {
            desk::close_projector(&mut world.desk, guard, window, pattern, display)
        })
        .await
    }

    async fn owned_by(&self, owner: &WindowRef, class_name: &str) -> Result<Vec<WindowRef>> {
        Ok(self.world().desk.owned_by(owner.id, class_name))
    }

    async fn close_menu(
        &self,
        menu: &WindowRef,
        owner: &WindowRef,
        class_name: &str,
        guard: &TimerGuard,
    ) -> Result<()> {
        let touched = self.placement(menu).await.ok().map(|placement| placement.display);
        self.change("close_menu", touched.into_iter().collect(), |world| {
            desk::close_menu(&mut world.desk, guard, menu, owner, class_name)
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
    async fn in_meeting(&self, _config: &Config) -> Result<bool> {
        Ok(self.world().in_meeting)
    }

    /// The same rule as the real one about where the panel may be.
    async fn participants(&self, config: &Config) -> Result<ParticipantList> {
        self.world().meeting()?;
        super::zoom_panel::locate(self, self, config, false).await?;
        let world = self.world();
        world.meeting()?;
        Ok(world.list())
    }

    async fn search(&self, config: &Config, wanted: &Wanted) -> Result<ParticipantList> {
        zoom_search::search(&MockPanel { system: self, config }, &mut Memory::default(), wanted).await
    }

    async fn spotlighted(&self, config: &Config, id: &str) -> Result<bool> {
        let person = self.person_to_act_on(config, id).await?;
        let (person, menu) = {
            let world = self.world();
            let person = world.participant(&person.id)?;
            let menu = world.menu_of(&person);
            (person, menu)
        };
        zoom_menu::spotlighted(&menu, &config.zoom, &person)
    }

    async fn spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act_on(config, id, MenuAction::Spotlight, "spotlight").await
    }

    async fn add_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act_on(config, id, MenuAction::AddSpotlight, "add_spotlight").await
    }

    async fn remove_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.act_on(config, id, MenuAction::RemoveSpotlight, "remove_spotlight").await
    }
}
