//! Everything that depends on the laptop: screens, scene names, window titles and Zoom texts.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::platform::mock::{simulated_display_id, SIMULATED_MEETING_CLASS, SIMULATED_TOOLBAR_CLASS, SIMULATED_ZOOM};
use crate::platform::{Display, PlatformError, Source, Sources};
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
    pub operator: u32,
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
    pub operator: String,
    pub timer: String,
    pub tv: String,
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self { app: 1, operator: 2, timer: 3, tv: 4, expected_count: 4, monitors: MonitorIds::default() }
    }
}

impl DisplayConfig {
    pub fn find_tv(&self, displays: &[Display]) -> Result<Display, PlatformError> {
        find(displays, &self.monitors.tv, self.tv, "la pantalla de las teles")
    }

    pub fn find_operator(&self, displays: &[Display]) -> Result<Display, PlatformError> {
        find(displays, &self.monitors.operator, self.operator, "el monitor del equipo AV")
    }

    /// The numbers are only shown to people, so they follow the monitors that were chosen.
    pub fn update_numbers(&mut self, displays: &[Display]) {
        let ids = &self.monitors;
        for (id, number) in [
            (&ids.app, &mut self.app),
            (&ids.operator, &mut self.operator),
            (&ids.timer, &mut self.timer),
            (&ids.tv, &mut self.tv),
        ] {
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
    /// Scene that captures the TVs.
    pub tv_scene: String,
    /// Scene with the webcam, used the rest of the time.
    pub webcam_scene: String,
}

impl Default for ObsConfig {
    fn default() -> Self {
        Self {
            host: "localhost".into(),
            port: 4455,
            password: String::new(),
            tv_scene: String::new(),
            webcam_scene: String::new(),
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
    pub jw_media: WindowPattern,
    /// Both meeting windows look the same, but only the main one owns the toolbar, which has this class.
    pub zoom_toolbar_class: String,
    /// Title that the app gives to the second window, so OBS can tell it from the main one.
    pub zoom_second_title: String,
}

impl Default for WindowsConfig {
    fn default() -> Self {
        Self {
            zoom_main: WindowPattern::default(),
            zoom_second: WindowPattern::default(),
            zoom_participants: WindowPattern::default(),
            jw_media: WindowPattern::default(),
            zoom_toolbar_class: "ZPToolBarParentWndClass".into(),
            zoom_second_title: "Zoom Reunión - Teles".into(),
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
            WindowRole::ZoomParticipants => self.zoom_participants.clone(),
            WindowRole::JwMedia => self.jw_media.clone(),
        }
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

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ZoomConfig {
    /// Name of this laptop in the meeting (the OBS virtual camera).
    pub own_name: String,
    /// Window shown on the TVs during an assignment.
    pub assignment_window: ZoomWindow,
    pub more_menu: String,
    pub spotlight: String,
    pub add_spotlight: String,
    pub remove_spotlight: String,
}

impl Default for ZoomConfig {
    fn default() -> Self {
        Self {
            own_name: String::new(),
            assignment_window: ZoomWindow::Main,
            more_menu: "Más".into(),
            spotlight: "Destacar para todos".into(),
            add_spotlight: "Añadir destacado".into(),
            remove_spotlight: "Quitar destacado".into(),
        }
    }
}

/// Keys written like `F1` or `Ctrl+F1`. Empty means no shortcut.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShortcutConfig {
    pub show_image: String,
    pub hide_image: String,
    pub start_assignment: String,
    pub end_assignment: String,
}

impl Default for ShortcutConfig {
    fn default() -> Self {
        Self {
            show_image: "F1".into(),
            hide_image: "F2".into(),
            start_assignment: "F3".into(),
            end_assignment: "F4".into(),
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
}

impl Default for TimingConfig {
    fn default() -> Self {
        Self { step_seconds: 10, verify_seconds: 3 }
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
                    operator: simulated_display_id(2),
                    timer: simulated_display_id(3),
                    tv: simulated_display_id(4),
                },
                ..Default::default()
            },
            obs: ObsConfig {
                tv_scene: "Audio y video".into(),
                webcam_scene: "Discursante".into(),
                ..Default::default()
            },
            windows: WindowsConfig {
                zoom_main: meeting("Zoom principal (simulado)"),
                zoom_second: meeting("Zoom segunda (simulado)"),
                zoom_participants: by_title("Participantes (simulado)"),
                jw_media: by_title("JW Library multimedia (simulado)"),
                zoom_toolbar_class: SIMULATED_TOOLBAR_CLASS.into(),
                zoom_second_title: "Zoom segunda (simulado) - Teles".into(),
            },
            timer: TimerConfig { program: "Timer (simulado)".into(), absent: false },
            zoom: ZoomConfig { own_name: "Audio y Video".into(), ..Default::default() },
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
        if [displays.app, displays.operator, displays.timer, displays.tv].contains(&0) {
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
        if [(&ids.app, displays.app), (&ids.operator, displays.operator), (&ids.tv, displays.tv)]
            .into_iter()
            .any(|(id, number)| same_as_timer(id, number))
        {
            return Err("La pantalla del timer no se puede usar para otra cosa.".into());
        }
        if !(1..=60).contains(&self.timing.step_seconds) {
            return Err("El tiempo máximo por paso debe estar entre 1 y 60 segundos.".into());
        }
        if !(1..=30).contains(&self.timing.verify_seconds) {
            return Err("El tiempo de comprobación debe estar entre 1 y 30 segundos.".into());
        }
        Ok(())
    }

    /// Settings still empty, in words the volunteer can read. With Zoom by hand, the ones that
    /// only serve to control it are not needed. The main window is: without it nobody knows which one
    /// is the second.
    pub fn missing(&self, zoom_by_hand: bool) -> Vec<&'static str> {
        let windows = &self.windows;
        let for_zoom = |empty: bool| empty && !zoom_by_hand;
        let for_timer = |empty: bool| empty && !self.timer.absent;
        let monitors = &self.displays.monitors;
        [
            (monitors.tv.is_empty(), "pantalla de las teles"),
            (for_timer(monitors.timer.is_empty()), "pantalla del timer"),
            (for_timer(self.timer.program.trim().is_empty()), "programa del timer"),
            (self.obs.tv_scene.trim().is_empty(), "escena de las teles en OBS"),
            (self.obs.webcam_scene.trim().is_empty(), "escena de la cámara en OBS"),
            (windows.zoom_main.is_empty(), WindowRole::ZoomMain.label()),
            (windows.zoom_second.is_empty(), WindowRole::ZoomSecond.label()),
            (windows.zoom_toolbar_class.trim().is_empty(), "clase de la barra de herramientas de Zoom"),
            (windows.zoom_second_title.trim().is_empty(), "título para la segunda ventana de Zoom"),
            (for_zoom(windows.zoom_participants.is_empty()), WindowRole::ZoomParticipants.label()),
            (windows.jw_media.is_empty(), WindowRole::JwMedia.label()),
            (for_zoom(self.zoom.own_name.trim().is_empty()), "nombre de esta laptop en Zoom"),
        ]
        .into_iter()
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

pub struct ConfigFile {
    path: PathBuf,
    defaults: Config,
}

impl ConfigFile {
    pub fn new(dir: &Path, defaults: Config) -> Self {
        Self { path: dir.join("config.json"), defaults }
    }

    fn read(&self) -> Loaded<Config> {
        let mut value = match storage::load_json::<Value>(&self.path) {
            Loaded::Ok(value) => value,
            Loaded::Missing => return Loaded::Missing,
            Loaded::Damaged => return Loaded::Damaged,
        };
        if let Ok(defaults) = serde_json::to_value(&self.defaults) {
            fill_missing(&mut value, &defaults);
        }
        serde_json::from_value(value).map_or(Loaded::Damaged, Loaded::Ok)
    }

    /// Returns the settings to use and, if the file is unusable, a warning to show.
    pub fn load(&self) -> (Config, Option<String>) {
        match self.read() {
            Loaded::Ok(config) => match config.check_valid() {
                Ok(()) => (config, None),
                Err(problem) => (
                    self.defaults.clone(),
                    Some(format!("La configuración guardada no es válida: {problem} Se usan los valores iniciales.")),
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
                Some(
                    "El archivo de configuración está dañado. Se usan los valores iniciales y el archivo no se ha tocado."
                        .into(),
                ),
            ),
        }
    }

    pub fn save(&self, config: &Config) -> Result<(), String> {
        config.check_valid()?;
        let write = || -> io::Result<()> {
            if let Loaded::Damaged = self.read() {
                storage::set_aside(&self.path)?;
            }
            storage::save_json(&self.path, config)
        };
        write().map_err(|error| format!("No se pudo guardar la configuración: {error}"))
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
            "\u{feff}{\"obs\":{\"tvScene\":\"Teles\"},\"displays\":{\"tv\":2,\"operator\":4}}",
        )
        .unwrap();
        let (config, warning) = ConfigFile::new(&dir, Config::default()).load();
        assert_eq!(warning, None);
        assert_eq!(config.obs.tv_scene, "Teles");
        assert_eq!(config.obs.port, 4455);
        assert_eq!((config.displays.tv, config.displays.timer), (2, 3));
    }

    #[test]
    fn damaged_file_is_reported_and_never_lost() {
        let dir = storage::test_dir();
        let path = dir.join("config.json");
        fs::write(&path, "{ roto").unwrap();
        let file = ConfigFile::new(&dir, Config::default());

        let (config, warning) = file.load();
        assert_eq!(config, Config::default());
        assert!(warning.unwrap().contains("dañado"));
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ roto");

        file.save(&Config::simulated()).unwrap();
        assert_eq!(file.load(), (Config::simulated(), None));
        let kept = fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.file_name().to_string_lossy().contains("damaged"))
            .map(|entry| fs::read_to_string(entry.path()).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(kept, ["{ roto"]);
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
        assert_eq!(Config::default().missing(false).len(), 10);
        assert_eq!(Config::default().missing(true).len(), 8);
        let absent = Config { timer: TimerConfig { absent: true, ..Default::default() }, ..Default::default() };
        assert_eq!(absent.missing(true).len(), 6);
        assert!(Config::simulated().missing(false).is_empty());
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
}
