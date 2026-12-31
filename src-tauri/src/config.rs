//! Everything that depends on the laptop: screens, scene names, window titles and Zoom texts.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::backup::{self, Backup};
use crate::platform::mock::{
    simulated_display_id, SIMULATED_ASSIGNMENT_SOURCE, SIMULATED_IMAGE_SCENE, SIMULATED_JW, SIMULATED_JW_CLASS,
    SIMULATED_JW_MEDIA_TITLE, SIMULATED_JW_SOURCE, SIMULATED_MEETING_CLASS, SIMULATED_OBS, SIMULATED_PROJECTOR_SCENE,
    SIMULATED_SPEAKER_SOURCE, SIMULATED_TOOLBAR_CLASS, SIMULATED_ZOOM,
};
use crate::platform::zoom_panel::split_count;
use crate::platform::{Display, PlatformError, Source, Sources, ZoomUse};
use crate::storage::{self, Loaded};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub displays: DisplayConfig,
    pub obs: ObsConfig,
    pub windows: WindowsConfig,
    pub timer: TimerConfig,
    pub zoom: ZoomConfig,
    pub shortcuts: ShortcutConfig,
    pub timing: TimingConfig,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DisplayConfig {
    pub app: u32,
    /// Never touched by the app.
    pub timer: u32,
    pub tv: u32,
    pub expected_count: u32,
    /// Which monitor each one is. The numbers above are only how they were numbered last time.
    pub monitors: MonitorIds,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct MonitorIds {
    pub app: String,
    pub timer: String,
    pub tv: String,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self { app: 1, timer: 3, tv: 4, expected_count: 4, monitors: MonitorIds::default() }
    }
}

impl DisplayConfig {
    pub fn find_tv(&self, displays: &[Display]) -> Result<Display, PlatformError> {
        find(displays, &self.monitors.tv, self.tv, "la pantalla de las teles")
    }

    pub fn find_timer(&self, displays: &[Display]) -> Result<Display, PlatformError> {
        find(displays, &self.monitors.timer, self.timer, "la pantalla del timer")
    }

    /// The numbers are only shown to people, so they follow the monitors that were chosen.
    pub fn update_numbers(&mut self, displays: &[Display]) {
        let ids = &self.monitors;
        for (id, number) in [(&ids.app, &mut self.app), (&ids.timer, &mut self.timer), (&ids.tv, &mut self.tv)] {
            if let Some(display) = displays.iter().find(|display| !id.is_empty() && display.id == *id) {
                *number = display.index;
            }
        }
    }
}

/// Only by its identifier. Falling back to the number could end up on the screen of the timer.
fn find(displays: &[Display], id: &str, number: u32, what: &str) -> Result<Display, PlatformError> {
    if id.is_empty() {
        return Err(PlatformError::Other(format!("Falta elegir {what} en Configuración.")));
    }
    let mut found = displays.iter().filter(|display| display.id == id);
    match (found.next(), found.next()) {
        (Some(display), None) => Ok(display.clone()),
        (Some(_), Some(_)) => Err(PlatformError::Other(format!(
            "Windows no distingue {what} de otra igual. Avisa a quien mantiene la app."
        ))),
        (None, _) => Err(PlatformError::Other(format!(
            "No aparece {what}, que era la número {number}. Revisa el cable, o elígela otra vez en Configuración."
        ))),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ObsConfig {
    pub host: String,
    pub port: u16,
    pub password: String,
    /// Scene that the projector shows on the TVs. The app shows one of its sources and hides the rest.
    pub projector_scene: String,
    /// Scene that goes to Zoom while an image is shown. It captures the window of JW Library.
    pub image_scene: String,
    /// Scene with the webcam, used the rest of the time.
    pub webcam_scene: String,
    pub sources: ProjectorSources,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            host: "localhost".into(),
            port: 4455,
            password: String::new(),
            projector_scene: String::new(),
            image_scene: String::new(),
            webcam_scene: String::new(),
            sources: ProjectorSources::default(),
        }
    }
}

/// Sources of the scene of the projector. Speaker and assignment may be the same one, when the
/// assignment is seen in the second Zoom window.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ProjectorSources {
    pub jw_library: String,
    pub speaker: String,
    pub assignment: String,
}

/// What the projector can show on the TVs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TvSource {
    JwLibrary,
    Speaker,
    Assignment,
}

impl TvSource {
    pub const ALL: [TvSource; 3] = [TvSource::JwLibrary, TvSource::Speaker, TvSource::Assignment];

    pub fn label(self) -> &'static str {
        match self {
            Self::JwLibrary => "fuente de JW Library en el proyector",
            Self::Speaker => "fuente del discursante en el proyector",
            Self::Assignment => "fuente de la asignación en el proyector",
        }
    }
}

impl ProjectorSources {
    pub fn get(&self, source: TvSource) -> &str {
        match source {
            TvSource::JwLibrary => self.jw_library.trim(),
            TvSource::Speaker => self.speaker.trim(),
            TvSource::Assignment => self.assignment.trim(),
        }
    }
}

/// A window matches when every non-empty field does: the same program, and part of the title and of
/// the class.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowPattern {
    pub title: String,
    pub process: String,
    pub class_name: String,
    /// Tells apart two windows that are otherwise equal. `WindowsConfig::pattern` fills it.
    #[serde(skip)]
    pub owns: Option<Owns>,
}

/// Whether a window owns another one of this exact class, even a hidden one.
#[derive(Clone, Debug, PartialEq)]
pub struct Owns {
    pub class_name: String,
    /// `false` looks for the window that does not own it.
    pub expected: bool,
}

impl WindowPattern {
    pub fn is_empty(&self) -> bool {
        [&self.title, &self.process, &self.class_name].iter().all(|field| field.trim().is_empty())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowsConfig {
    pub zoom_main: WindowPattern,
    pub zoom_second: WindowPattern,
    pub zoom_participants: WindowPattern,
    /// Either window of JW Library: both look the same, and the one on the TVs is the one for multimedia.
    pub jw_media: WindowPattern,
    /// Title that the app gives to that one, so OBS can tell it from the main one.
    pub jw_media_title: String,
    /// Both meeting windows look the same, but only the main one owns the toolbar, which has this class.
    pub zoom_toolbar_class: String,
    /// Title that the app gives to the second window, so OBS can tell it from the main one.
    pub zoom_second_title: String,
    /// A full screen projector of OBS. It is also recognized by filling the screen of the TVs.
    pub obs_projector: WindowPattern,
}

impl Default for WindowsConfig {
    fn default() -> Self {
        Self {
            zoom_main: WindowPattern::default(),
            zoom_second: WindowPattern::default(),
            zoom_participants: WindowPattern::default(),
            jw_media: WindowPattern::default(),
            jw_media_title: "JW Library - Teles".into(),
            zoom_toolbar_class: "ZPToolBarParentWndClass".into(),
            zoom_second_title: "Zoom Reunión - Teles".into(),
            // From the code of OBS, in Spanish. Its class is still unknown.
            obs_projector: WindowPattern { title: "Proyector".into(), process: "obs64".into(), ..Default::default() },
        }
    }
}

/// What each window is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum WindowRole {
    ZoomMain,
    ZoomSecond,
    ZoomParticipants,
    JwMedia,
}

impl WindowRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::ZoomMain => "ventana principal de Zoom",
            Self::ZoomSecond => "segunda ventana de Zoom",
            Self::ZoomParticipants => "panel de participantes de Zoom",
            Self::JwMedia => "ventana multimedia de JW Library",
        }
    }
}

impl WindowsConfig {
    /// Closing a window needs both: the program alone would also match the main window of OBS.
    pub fn knows_the_projector(&self) -> bool {
        !self.obs_projector.title.trim().is_empty() && !self.obs_projector.process.trim().is_empty()
    }

    /// The title is not needed: the app changes it.
    pub fn knows_jw_library(&self) -> bool {
        !self.jw_media.process.trim().is_empty() && !self.jw_media.class_name.trim().is_empty()
    }

    pub fn pattern(&self, role: WindowRole) -> WindowPattern {
        let toolbar = self.zoom_toolbar_class.trim();
        let meeting = |window: &WindowPattern, expected| {
            let mut window = window.clone();
            if !toolbar.is_empty() {
                window.owns = Some(Owns { class_name: toolbar.into(), expected });
                // The app changes a title, so whichever was chosen says nothing about which window it is.
                if !window.class_name.trim().is_empty() {
                    window.title.clear();
                }
            }
            window
        };
        match role {
            WindowRole::ZoomMain => meeting(&self.zoom_main, true),
            WindowRole::ZoomSecond => meeting(&self.zoom_second, false),
            WindowRole::ZoomParticipants => {
                let title = split_count(&self.zoom_participants.title).0.into();
                WindowPattern { title, ..self.zoom_participants.clone() }
            }
            WindowRole::JwMedia => self.jw_media.clone(),
        }
    }

    /// Leaves out of the title of the participants panel how many there were when it was chosen.
    pub fn forget_count(&mut self) {
        self.zoom_participants.title = self.pattern(WindowRole::ZoomParticipants).title;
    }
}

/// How to recognize the timer, which the app never touches. Its screen is with the others.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct TimerConfig {
    /// Every window of this program is protected.
    pub program: String,
    /// This computer has no timer. Only the trial app accepts it.
    pub absent: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ZoomWindow {
    #[default]
    Main,
    Second,
}

/// What the app reads and chooses in Zoom. The texts depend on the language and the version of Zoom.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomConfig {
    /// Window shown on the TVs during an assignment.
    pub assignment_window: ZoomWindow,
    /// Start of the menu button of each participant, followed by the name: "Más opciones para Ana".
    pub more_options: String,
    /// Word that marks this laptop in the participants panel, as in "(Anfitrión, yo)".
    pub me_marker: String,
    /// What the row of a participant says when the camera is on.
    pub video_on: String,
    /// What the row of a participant says when the camera is off.
    pub video_off: String,
    /// Button of the row that only appears while the camera is on.
    pub stop_video: String,
    /// Options of the menu of a participant. Chosen only by their exact text: "Quitar", which is
    /// only part of one of them, takes the person out of the meeting.
    pub spotlight: String,
    /// What the menu offers instead of `spotlight` when somebody is already spotlighted.
    pub replace_spotlight: String,
    pub add_spotlight: String,
    pub remove_spotlight: String,
    /// Class of the window of that menu. Its owner is the participants panel.
    pub menu_class: String,
    /// How to open that menu.
    pub menu_open: ZoomAccess,
    /// How to close that menu without choosing anything.
    pub menu_close: MenuClose,
    /// How to read the participants panel.
    pub panel_reading: ZoomAccess,
}

/// The two interfaces of Windows to read and use another program. In a meeting of 50 the panel was
/// read well only with MSAA (`scripts/prueba-lista-zoom.ps1`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum ZoomAccess {
    #[default]
    Msaa,
    UiAutomation,
}

/// Ways of closing the menu of a participant without choosing anything. Which ones Zoom accepts is
/// tested with `scripts/prueba-invoke-zoom.ps1`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum MenuClose {
    /// "Invoke" on the button that opened it, as clicking it again.
    Invoke,
    /// "Collapse" on that button. No button of the readings offered it.
    Collapse,
    /// Asks the window of the menu to close, as the app does with the projector.
    #[default]
    CloseWindow,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        Self {
            assignment_window: ZoomWindow::Main,
            more_options: "Más opciones para".into(),
            me_marker: "yo".into(),
            video_on: "Vídeo activado".into(),
            video_off: "Vídeo desactivado".into(),
            stop_video: "Detener vídeo".into(),
            spotlight: "Destacar para todos".into(),
            replace_spotlight: "Reemplazar destacado".into(),
            add_spotlight: "Añadir destacado".into(),
            remove_spotlight: "Quitar destacado".into(),
            menu_class: "WCN_ModelessWnd".into(),
            menu_open: ZoomAccess::default(),
            menu_close: MenuClose::default(),
            panel_reading: ZoomAccess::default(),
        }
    }
}

impl ZoomConfig {
    /// Texts needed to read the participants panel, with how Settings names them.
    pub fn reading_texts(&self) -> [(&str, &'static str); 5] {
        [
            (self.more_options.trim(), "texto de Zoom: menú de cada participante"),
            (self.me_marker.trim(), "texto de Zoom: marca de esta laptop"),
            (self.video_on.trim(), "texto de Zoom: cámara encendida"),
            (self.video_off.trim(), "texto de Zoom: cámara apagada"),
            (self.stop_video.trim(), "texto de Zoom: botón para detener el vídeo"),
        ]
    }

    /// What is needed to spotlight through the menu of each participant.
    pub fn menu_texts(&self) -> [(&str, &'static str); 5] {
        [
            (self.spotlight.trim(), "texto de Zoom: destacar"),
            (self.replace_spotlight.trim(), "texto de Zoom: reemplazar destacado"),
            (self.add_spotlight.trim(), "texto de Zoom: añadir destacado"),
            (self.remove_spotlight.trim(), "texto de Zoom: quitar destacado"),
            (self.menu_class.trim(), "clase de la ventana del menú de Zoom"),
        ]
    }
}

/// Keys written like `F1` or `Ctrl+F1`. Empty means no shortcut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutConfig {
    pub put_speaker: String,
    pub show_image: String,
    pub hide_image: String,
    pub start_assignment: String,
    pub end_assignment: String,
    pub restore: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            // The two that came later start without a key, so an app already in use does not take another one
            // from the other programs until somebody chooses it.
            put_speaker: String::new(),
            show_image: "F1".into(),
            hide_image: "F2".into(),
            start_assignment: "F3".into(),
            end_assignment: "F4".into(),
            restore: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TimingConfig {
    /// How long a step may take before it counts as failed.
    pub step_seconds: u32,
    /// How long to wait for a finished step to show its effect.
    pub verify_seconds: u32,
    /// How long a Zoom menu stays open before an option is chosen. Zoom may ignore one chosen sooner.
    pub menu_pause_ms: u32,
    /// How long to wait after spotlighting the first person before adding the second. Zoom may
    /// ignore the second one if it comes sooner.
    pub spotlight_pause_ms: u32,
    /// How long Zoom takes to show the new rows of the participants list after moving it.
    pub list_pause_ms: u32,
    /// Extra time for a step that may have to look for somebody in the whole list of Zoom.
    pub search_seconds: u32,
    /// How long Zoom may take to answer each time it is read or used.
    pub zoom_read_seconds: u32,
    /// How long a Zoom menu may take to open or to close.
    pub menu_wait_seconds: u32,
}

impl TimingConfig {
    pub fn step(&self) -> Duration {
        Duration::from_secs(self.step_seconds.into())
    }

    pub fn search(&self) -> Duration {
        Duration::from_secs(self.search_seconds.into())
    }

    pub fn zoom_read(&self) -> Duration {
        Duration::from_secs(self.zoom_read_seconds.into())
    }

    pub fn menu_wait(&self) -> Duration {
        Duration::from_secs(self.menu_wait_seconds.into())
    }

    /// For whoever waits for one reading of Zoom: a bit more, so the reading gives the reason.
    pub fn one_look(&self) -> Duration {
        self.zoom_read() + Duration::from_secs(1)
    }
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self {
            step_seconds: 10,
            verify_seconds: 3,
            menu_pause_ms: 500,
            spotlight_pause_ms: 4000,
            list_pause_ms: 400,
            search_seconds: 30,
            zoom_read_seconds: 10,
            menu_wait_seconds: 6,
        }
    }
}

impl Config {
    /// Values that match the simulated system in `platform::mock`.
    pub fn simulated() -> Self {
        let by_title = |title: &str| WindowPattern { title: title.into(), ..Default::default() };
        let meeting = |title: &str| WindowPattern {
            process: SIMULATED_ZOOM.into(),
            class_name: SIMULATED_MEETING_CLASS.into(),
            ..by_title(title)
        };
        Self {
            displays: DisplayConfig {
                monitors: MonitorIds {
                    app: simulated_display_id(1),
                    timer: simulated_display_id(3),
                    tv: simulated_display_id(4),
                },
                ..Default::default()
            },
            obs: ObsConfig {
                projector_scene: SIMULATED_PROJECTOR_SCENE.into(),
                image_scene: SIMULATED_IMAGE_SCENE.into(),
                webcam_scene: "Discursante".into(),
                sources: ProjectorSources {
                    jw_library: SIMULATED_JW_SOURCE.into(),
                    speaker: SIMULATED_SPEAKER_SOURCE.into(),
                    assignment: SIMULATED_ASSIGNMENT_SOURCE.into(),
                },
                ..Default::default()
            },
            windows: WindowsConfig {
                zoom_main: meeting("Zoom principal (simulado)"),
                zoom_second: meeting("Zoom segunda (simulado)"),
                zoom_participants: by_title("Participantes (simulado)"),
                jw_media: WindowPattern {
                    process: SIMULATED_JW.into(),
                    class_name: SIMULATED_JW_CLASS.into(),
                    ..by_title(SIMULATED_JW)
                },
                jw_media_title: SIMULATED_JW_MEDIA_TITLE.into(),
                zoom_toolbar_class: SIMULATED_TOOLBAR_CLASS.into(),
                zoom_second_title: "Zoom segunda (simulado) - Teles".into(),
                obs_projector: WindowPattern {
                    title: "Proyector".into(),
                    process: SIMULATED_OBS.into(),
                    ..Default::default()
                },
            },
            timer: TimerConfig { program: "Timer (simulado)".into(), absent: false },
            ..Default::default()
        }
    }

    /// First settings for this equipment. What is real starts empty, never with simulated names.
    pub fn defaults_for(sources: Sources) -> Self {
        let from = |source| if source == Source::Simulated { Self::simulated() } else { Self::default() };
        Self {
            displays: from(sources.displays).displays,
            obs: from(sources.obs).obs,
            windows: from(sources.windows).windows,
            timer: from(sources.windows).timer,
            zoom: from(sources.zoom).zoom,
            ..Default::default()
        }
    }

    /// Settings that make no sense and must not be saved.
    pub fn check_valid(&self) -> Result<(), String> {
        let displays = &self.displays;
        if [displays.app, displays.timer, displays.tv].contains(&0) {
            return Err("Los números de pantalla empiezan en 1.".into());
        }
        let ids = &displays.monitors;
        if self.timer.absent && !(ids.timer.is_empty() && self.timer.program.trim().is_empty()) {
            return Err(
                "Dice que este equipo no tiene timer, pero también cuál es. Quita su pantalla y su programa, o desmarca la casilla."
                    .into(),
            );
        }
        // The numbers only count while nobody has chosen the monitors.
        let same_as_timer = |id: &str, number: u32| match (id, ids.timer.as_str()) {
            ("", "") => number == displays.timer && !self.timer.absent,
            (id, timer) => id == timer,
        };
        if [(&ids.app, displays.app), (&ids.tv, displays.tv)].into_iter().any(|(id, number)| same_as_timer(id, number))
        {
            return Err("La pantalla del timer no se puede usar para otra cosa.".into());
        }
        let sources = &self.obs.sources;
        let jw = sources.get(TvSource::JwLibrary);
        if !jw.is_empty() && [TvSource::Speaker, TvSource::Assignment].iter().any(|other| sources.get(*other) == jw) {
            return Err(
                "La fuente de JW Library en el proyector debe ser otra que la del discursante y la de la asignación."
                    .into(),
            );
        }
        if !(1..=60).contains(&self.timing.step_seconds) {
            return Err("El tiempo máximo por paso debe estar entre 1 y 60 segundos.".into());
        }
        if !(1..=30).contains(&self.timing.verify_seconds) {
            return Err("El tiempo de comprobación debe estar entre 1 y 30 segundos.".into());
        }
        if self.timing.menu_pause_ms > 2000 {
            return Err("La pausa antes de elegir en el menú de Zoom no puede pasar de 2000 milisegundos.".into());
        }
        if self.timing.spotlight_pause_ms > 15_000 {
            return Err("La pausa antes de añadir a la segunda persona no puede pasar de 15000 milisegundos.".into());
        }
        if self.timing.list_pause_ms > 2000 {
            return Err("La pausa al mover la lista de Zoom no puede pasar de 2000 milisegundos.".into());
        }
        if !(1..=120).contains(&self.timing.search_seconds) {
            return Err("El tiempo para buscar en la lista de Zoom debe estar entre 1 y 120 segundos.".into());
        }
        if !(2..=30).contains(&self.timing.zoom_read_seconds) {
            return Err("El tiempo para que Zoom responda debe estar entre 2 y 30 segundos.".into());
        }
        if !(1..=15).contains(&self.timing.menu_wait_seconds) {
            return Err("El tiempo para que Zoom abra un menú debe estar entre 1 y 15 segundos.".into());
        }
        Ok(())
    }

    /// Settings still empty, in words the volunteer can read. Only the ones for what the app does in
    /// Zoom are needed. The main window always is: without it nobody knows which one is the second.
    pub fn missing(&self, zoom: ZoomUse) -> Vec<&'static str> {
        let windows = &self.windows;
        let for_zoom = |empty: bool| empty && zoom != ZoomUse::ByHand;
        // Spotlights and assignments need the app to control Zoom.
        let for_control = |empty: bool| empty && zoom == ZoomUse::Controls;
        let for_timer = |empty: bool| empty && !self.timer.absent;
        let monitors = &self.displays.monitors;
        [
            (monitors.tv.is_empty(), "pantalla de las teles"),
            (for_timer(monitors.timer.is_empty()), "pantalla del timer"),
            (for_timer(self.timer.program.trim().is_empty()), "programa del timer"),
            (self.obs.projector_scene.trim().is_empty(), "escena del proyector en OBS"),
            (self.obs.image_scene.trim().is_empty(), "escena con la imagen en OBS"),
            (self.obs.webcam_scene.trim().is_empty(), "escena de la cámara en OBS"),
            (self.obs.sources.get(TvSource::JwLibrary).is_empty(), TvSource::JwLibrary.label()),
            (self.obs.sources.get(TvSource::Speaker).is_empty(), TvSource::Speaker.label()),
            (for_control(self.obs.sources.get(TvSource::Assignment).is_empty()), TvSource::Assignment.label()),
            (!windows.knows_the_projector(), "cómo reconocer el proyector de OBS (programa y título)"),
            (windows.zoom_main.is_empty(), WindowRole::ZoomMain.label()),
            (windows.zoom_second.is_empty(), WindowRole::ZoomSecond.label()),
            (windows.zoom_toolbar_class.trim().is_empty(), "clase de la barra de herramientas de Zoom"),
            (windows.zoom_second_title.trim().is_empty(), "título para la segunda ventana de Zoom"),
            (for_zoom(windows.zoom_participants.is_empty()), WindowRole::ZoomParticipants.label()),
            (!windows.knows_jw_library(), "ventana multimedia de JW Library (programa y clase)"),
            (windows.jw_media_title.trim().is_empty(), "título para la ventana multimedia de JW Library"),
        ]
        .into_iter()
        .chain(self.zoom.reading_texts().map(|(text, label)| (for_zoom(text.is_empty()), label)))
        .chain(self.zoom.menu_texts().map(|(text, label)| (for_control(text.is_empty()), label)))
        .filter_map(|(empty, label)| empty.then_some(label))
        .collect()
    }
}

/// Keeps what the file says and takes the rest from the defaults, so an older file still works.
fn fill_missing(saved: &mut Value, defaults: &Value) {
    if let (Value::Object(saved), Value::Object(defaults)) = (saved, defaults) {
        for (key, default) in defaults {
            match saved.get_mut(key) {
                Some(value) => fill_missing(value, default),
                None => {
                    saved.insert(key.clone(), default.clone());
                }
            }
        }
    }
}

/// The settings that a file holds, even if it is older than some of them. `None` if they are not settings.
pub fn complete(mut saved: Value, defaults: &Config) -> Option<Config> {
    if let Ok(defaults) = serde_json::to_value(defaults) {
        fill_missing(&mut saved, &defaults);
    }
    serde_json::from_value(saved).ok()
}

/// The end of the warnings about a file that cannot be used.
const UNTOUCHED: &str = "El archivo no se ha tocado, y al guardar se apartará una copia.";

pub struct ConfigFile {
    path: PathBuf,
    defaults: Config,
}

impl ConfigFile {
    pub fn new(dir: &Path, defaults: Config) -> Self {
        Self { path: dir.join("config.json"), defaults }
    }

    fn read(&self) -> Loaded<Config> {
        match storage::load_json::<Value>(&self.path) {
            Loaded::Ok(value) => complete(value, &self.defaults).map_or(Loaded::Damaged, Loaded::Ok),
            Loaded::Missing => Loaded::Missing,
            Loaded::Damaged => Loaded::Damaged,
        }
    }

    /// See `backup::read`.
    pub fn read_backup(&self, text: &str, current: &Config) -> Result<Backup, String> {
        backup::read(text, &self.defaults, current)
    }

    /// Returns the settings to use and, if the file is unusable, a warning to show.
    pub fn load(&self) -> (Config, Option<String>) {
        match self.read() {
            Loaded::Ok(config) => match config.check_valid() {
                Ok(()) => (config, None),
                Err(problem) => (
                    self.defaults.clone(),
                    Some(format!(
                        "La configuración guardada no es válida: {problem} Se usan los valores iniciales. {UNTOUCHED}"
                    )),
                ),
            },
            Loaded::Missing => {
                let warning = storage::save_json(&self.path, &self.defaults)
                    .err()
                    .map(|error| format!("No se pudo crear el archivo de configuración: {error}"));
                (self.defaults.clone(), warning)
            }
            Loaded::Damaged => (
                self.defaults.clone(),
                Some(format!("El archivo de configuración está dañado. Se usan los valores iniciales. {UNTOUCHED}")),
            ),
        }
    }

    /// Returns where the file that was there went, if it could not be used.
    pub fn save(&self, config: &Config) -> Result<Option<PathBuf>, String> {
        config.check_valid()?;
        let usable = match self.read() {
            Loaded::Ok(saved) => saved.check_valid().is_ok(),
            Loaded::Missing => true,
            Loaded::Damaged => false,
        };
        if usable {
            storage::save_json(&self.path, config).map(|()| None)
        } else {
            storage::replace_unusable(&self.path, config).map(Some)
        }
        .map_err(|error| format!("No se pudo guardar la configuración: {error}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn first_run_creates_the_file_with_defaults() {
        let dir = storage::test_dir();
        let file = ConfigFile::new(&dir, Config::default());
        assert_eq!(file.load(), (Config::default(), None));
        assert!(dir.join("config.json").exists());
    }

    #[test]
    fn missing_fields_take_their_default() {
        let dir = storage::test_dir();
        fs::write(
            dir.join("config.json"),
            "\u{feff}{\"obs\":{\"projectorScene\":\"Teles\",\"tvScene\":\"Vieja\"},\"displays\":{\"tv\":2,\"operator\":4}}",
        )
        .unwrap();
        let (config, warning) = ConfigFile::new(&dir, Config::default()).load();
        assert_eq!(warning, None);
        assert_eq!(config.obs.projector_scene, "Teles");
        // The old scene of the TVs captured the screen that now shows the projector: it is not reused.
        assert_eq!(config.obs.image_scene, "");
        assert_eq!(config.obs.port, 4455);
        assert_eq!((config.displays.tv, config.displays.timer), (2, 3));
    }

    #[test]
    fn a_file_without_the_zoom_pauses_takes_them_and_keeps_the_rest() {
        let dir = storage::test_dir();
        fs::write(dir.join("config.json"), "{\"timing\":{\"stepSeconds\":20,\"verifySeconds\":5}}").unwrap();
        let (mut config, warning) = ConfigFile::new(&dir, Config::default()).load();
        assert_eq!(warning, None);
        let expected = TimingConfig { step_seconds: 20, verify_seconds: 5, ..Default::default() };
        assert_eq!(config.timing, expected);
        assert_eq!((expected.menu_pause_ms, expected.spotlight_pause_ms), (500, 4000));

        config.timing.menu_pause_ms = 2001;
        assert!(config.check_valid().unwrap_err().contains("menú"));
        config.timing = TimingConfig { spotlight_pause_ms: 15_001, ..Default::default() };
        assert!(config.check_valid().unwrap_err().contains("segunda persona"));
        config.timing = TimingConfig { zoom_read_seconds: 1, ..Default::default() };
        assert!(config.check_valid().unwrap_err().contains("responda"));
        config.timing = TimingConfig { menu_wait_seconds: 16, ..Default::default() };
        assert!(config.check_valid().unwrap_err().contains("abra un menú"));
    }

    #[test]
    fn damaged_file_is_reported_and_never_lost() {
        let dir = storage::test_dir();
        let path = dir.join("config.json");
        fs::write(&path, "{ roto").unwrap();
        let file = ConfigFile::new(&dir, Config::default());

        let (config, warning) = file.load();
        assert_eq!(config, Config::default());
        let warning = warning.unwrap();
        assert!(warning.contains("dañado") && warning.contains(UNTOUCHED), "{warning}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ roto");

        let copy = file.save(&Config::simulated()).unwrap().expect("a copy");
        assert_eq!(fs::read_to_string(copy).unwrap(), "{ roto");
        assert_eq!(file.load(), (Config::simulated(), None));
        assert_eq!(file.save(&Config::simulated()), Ok(None), "a good file is just replaced");
    }

    #[test]
    fn a_file_with_a_bad_value_is_never_lost() {
        let dir = storage::test_dir();
        let path = dir.join("config.json");
        let text = r#"{"obs":{"projectorScene":"Teles"},"timing":{"stepSeconds":0}}"#;
        fs::write(&path, text).unwrap();
        let file = ConfigFile::new(&dir, Config::default());

        let (config, warning) = file.load();
        assert_eq!(config, Config::default());
        let warning = warning.unwrap();
        assert!(warning.contains("entre 1 y 60 segundos") && warning.contains(UNTOUCHED), "{warning}");
        assert_eq!(fs::read_to_string(&path).unwrap(), text);

        let copy = file.save(&Config::simulated()).unwrap().expect("a copy");
        assert_eq!(fs::read_to_string(copy).unwrap(), text);
        assert_eq!(file.load(), (Config::simulated(), None));
    }

    #[test]
    fn the_timer_screen_cannot_be_reused() {
        let mut config = Config::default();
        config.displays.tv = config.displays.timer;
        assert!(config.check_valid().is_err());

        let dir = storage::test_dir();
        storage::save_json(&dir.join("config.json"), &config).unwrap();
        let (loaded, warning) = ConfigFile::new(&dir, Config::default()).load();
        assert_ne!(loaded.displays.tv, loaded.displays.timer);
        assert!(warning.is_some());
    }

    fn screen(index: u32, id: &str) -> Display {
        Display { index, id: id.into(), name: String::new(), x: 0, y: 0, width: 1, height: 1, primary: false }
    }

    #[test]
    fn a_screen_is_found_by_its_monitor_and_never_by_its_number() {
        let mut displays = DisplayConfig::default();
        let before = [screen(3, "timer"), screen(4, "teles")];
        assert!(displays.find_tv(&before).is_err(), "nobody has chosen it yet");

        displays.monitors = MonitorIds { tv: "teles".into(), timer: "timer".into(), ..Default::default() };
        assert_eq!(displays.find_tv(&before).unwrap().index, 4);
        // Windows swapped the numbers after reconnecting a cable.
        let after = [screen(4, "timer"), screen(3, "teles")];
        assert_eq!(displays.find_tv(&after).unwrap().id, "teles");
        // The TVs are off: the timer, now number 4, must not take their place.
        assert!(displays.find_tv(&after[..1]).unwrap_err().to_string().contains("número 4"));
        assert!(displays.find_tv(&[screen(1, "teles"), screen(2, "teles")]).is_err());

        displays.update_numbers(&after);
        assert_eq!((displays.tv, displays.timer), (3, 4));
    }

    #[test]
    fn the_timer_screen_is_protected_by_its_monitor() {
        let mut config = Config::simulated();
        // Old numbers may coincide without being the same screen.
        config.displays.tv = config.displays.timer;
        assert_eq!(config.check_valid(), Ok(()));
        config.displays.monitors.tv = config.displays.monitors.timer.clone();
        assert!(config.check_valid().is_err());
    }

    #[test]
    fn a_computer_without_timer_cannot_also_have_one() {
        let mut config = Config::default();
        // Number 3 is only where the timer is in the congregation.
        config.displays.tv = config.displays.timer;
        config.timer.absent = true;
        assert_eq!(config.check_valid(), Ok(()));
        config.timer.program = "Timer".into();
        assert!(config.check_valid().is_err());
    }

    #[test]
    fn choosing_the_tvs_first_does_not_depend_on_the_numbers() {
        let mut config = Config::default();
        config.displays.tv = config.displays.timer;
        config.displays.monitors.tv = "teles".into();
        assert_eq!(config.check_valid(), Ok(()));
    }

    #[test]
    fn both_zoom_windows_are_chosen_the_same_way_and_told_apart_by_the_toolbar() {
        let chosen =
            WindowPattern {
                title: "Reunión".into(), process: "Zoom".into(), class_name: "Meeting".into(), owns: None
            };
        let mut windows =
            WindowsConfig { zoom_main: chosen.clone(), zoom_second: chosen.clone(), ..Default::default() };
        let (main, second) = (windows.pattern(WindowRole::ZoomMain), windows.pattern(WindowRole::ZoomSecond));
        let by_toolbar = |expected| WindowPattern {
            title: String::new(),
            owns: Some(Owns { class_name: "ZPToolBarParentWndClass".into(), expected }),
            ..chosen.clone()
        };
        assert_eq!((&main, &second), (&by_toolbar(true), &by_toolbar(false)));
        assert!(!serde_json::to_string(&main).unwrap().contains("owns"));

        windows.zoom_toolbar_class = " ".into();
        assert_eq!(windows.pattern(WindowRole::ZoomMain), chosen);
    }

    #[test]
    fn real_defaults_list_what_is_still_unknown() {
        assert_eq!(Config::default().missing(ZoomUse::Controls).len(), 13);
        assert_eq!(Config::default().missing(ZoomUse::Reads).len(), 12);
        assert_eq!(Config::default().missing(ZoomUse::ByHand).len(), 11);
        let absent = Config { timer: TimerConfig { absent: true, ..Default::default() }, ..Default::default() };
        assert_eq!(absent.missing(ZoomUse::ByHand).len(), 9);
        let mut unknown = Config::simulated();
        unknown.windows.obs_projector.title.clear();
        assert_eq!(unknown.missing(ZoomUse::Controls), ["cómo reconocer el proyector de OBS (programa y título)"]);
        assert!(Config::simulated().missing(ZoomUse::Controls).is_empty());
        let mut jw = Config::simulated();
        jw.windows.jw_media.class_name.clear();
        jw.windows.jw_media_title = " ".into();
        assert_eq!(
            jw.missing(ZoomUse::ByHand),
            ["ventana multimedia de JW Library (programa y clase)", "título para la ventana multimedia de JW Library"]
        );
        let mut texts = Config::simulated();
        texts.zoom.video_on.clear();
        assert_eq!(texts.missing(ZoomUse::Reads), ["texto de Zoom: cámara encendida"]);
        assert!(texts.missing(ZoomUse::ByHand).is_empty());
        let mut menu = Config::simulated();
        menu.zoom.replace_spotlight = " ".into();
        menu.zoom.menu_class.clear();
        assert_eq!(
            menu.missing(ZoomUse::Controls),
            ["texto de Zoom: reemplazar destacado", "clase de la ventana del menú de Zoom"]
        );
        assert!(menu.missing(ZoomUse::Reads).is_empty(), "only needed to spotlight");
    }

    #[test]
    fn an_older_file_gets_what_is_new() {
        let mut saved = serde_json::to_value(Config::default()).unwrap();
        let zoom = saved["zoom"].as_object_mut().unwrap();
        for key in ["replaceSpotlight", "menuClass", "menuOpen", "menuClose", "panelReading"] {
            zoom.remove(key);
        }
        let timing = saved["timing"].as_object_mut().unwrap();
        for key in ["listPauseMs", "searchSeconds", "zoomReadSeconds", "menuWaitSeconds"] {
            timing.remove(key);
        }
        saved["windows"].as_object_mut().unwrap().remove("jwMediaTitle");
        // Somebody already used F5 before the app had these two.
        let shortcuts = saved["shortcuts"].as_object_mut().unwrap();
        shortcuts.remove("putSpeaker");
        shortcuts.remove("restore");
        shortcuts.insert("showImage".into(), "F5".into());
        let defaults = serde_json::to_value(Config::default()).unwrap();
        fill_missing(&mut saved, &defaults);
        let config: Config = serde_json::from_value(saved).unwrap();
        assert_eq!(config.zoom.replace_spotlight, "Reemplazar destacado");
        assert_eq!(
            (config.zoom.menu_class.as_str(), config.zoom.menu_close),
            ("WCN_ModelessWnd", MenuClose::CloseWindow)
        );
        assert_eq!((config.zoom.menu_open, config.zoom.panel_reading), (ZoomAccess::Msaa, ZoomAccess::Msaa));
        assert_eq!((config.timing.list_pause_ms, config.timing.search_seconds), (400, 30));
        assert_eq!((config.timing.zoom_read_seconds, config.timing.menu_wait_seconds), (10, 6));
        assert_eq!(config.windows.jw_media_title, "JW Library - Teles");
        assert_eq!(config.shortcuts, ShortcutConfig { show_image: "F5".into(), ..Default::default() });
        assert_eq!((config.shortcuts.put_speaker.as_str(), config.shortcuts.restore.as_str()), ("", ""));
    }

    #[test]
    fn real_parts_never_start_with_simulated_names() {
        assert_eq!(Config::defaults_for(Sources::SIMULATED), Config::simulated());
        let real_obs = Sources { obs: Source::Real, zoom: Source::ByHand, ..Sources::SIMULATED };
        let config = Config::defaults_for(real_obs);
        assert_eq!(config.windows, Config::simulated().windows);
        assert_eq!((config.obs, config.zoom), (ObsConfig::default(), ZoomConfig::default()));
        let real = Sources { displays: Source::Real, windows: Source::Real, ..real_obs };
        assert_eq!(Config::defaults_for(real), Config::default());
    }

    #[test]
    fn jw_library_never_shares_its_source() {
        let mut config = Config::simulated();
        config.obs.sources.assignment = config.obs.sources.speaker.clone();
        assert_eq!(config.check_valid(), Ok(()), "the assignment may be seen in the second window");
        config.obs.sources.speaker = format!(" {} ", config.obs.sources.jw_library);
        assert!(config.check_valid().is_err());
    }
}
