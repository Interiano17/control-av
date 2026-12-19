//! Everything that depends on the laptop: screens, scene names, window titles and Zoom texts.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::platform::{Source, Sources};
use crate::storage::{self, Loaded};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub displays: DisplayConfig,
    pub obs: ObsConfig,
    pub windows: WindowsConfig,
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
}

impl Default for DisplayConfig {
    fn default() -> Self {
        Self { app: 1, operator: 2, timer: 3, tv: 4, expected_count: 4 }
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

/// A window matches when it contains every non-empty field.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowPattern {
    pub title: String,
    pub process: String,
    pub class_name: String,
}

impl WindowPattern {
    pub fn is_empty(&self) -> bool {
        [&self.title, &self.process, &self.class_name].iter().all(|field| field.trim().is_empty())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct WindowsConfig {
    pub zoom_main: WindowPattern,
    pub zoom_second: WindowPattern,
    pub zoom_participants: WindowPattern,
    pub jw_media: WindowPattern,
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
        Self {
            obs: ObsConfig {
                tv_scene: "Audio y video".into(),
                webcam_scene: "Discursante".into(),
                ..Default::default()
            },
            windows: WindowsConfig {
                zoom_main: by_title("Zoom principal (simulado)"),
                zoom_second: by_title("Zoom segunda (simulado)"),
                zoom_participants: by_title("Participantes (simulado)"),
                jw_media: by_title("JW Library multimedia (simulado)"),
            },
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
        if [displays.app, displays.operator, displays.tv].contains(&displays.timer) {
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
    /// only serve to control it are not needed.
    pub fn missing(&self, zoom_by_hand: bool) -> Vec<&'static str> {
        let windows = &self.windows;
        let for_zoom = |empty: bool| empty && !zoom_by_hand;
        [
            (self.obs.tv_scene.trim().is_empty(), "escena de las teles en OBS"),
            (self.obs.webcam_scene.trim().is_empty(), "escena de la cámara en OBS"),
            (for_zoom(windows.zoom_main.is_empty()), "ventana principal de Zoom"),
            (windows.zoom_second.is_empty(), "segunda ventana de Zoom"),
            (for_zoom(windows.zoom_participants.is_empty()), "panel de participantes de Zoom"),
            (windows.jw_media.is_empty(), "ventana multimedia de JW Library"),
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

    #[test]
    fn real_defaults_list_what_is_still_unknown() {
        assert_eq!(Config::default().missing(false).len(), 7);
        assert_eq!(Config::default().missing(true).len(), 4);
        assert!(Config::simulated().missing(false).is_empty());
    }

    #[test]
    fn real_parts_never_start_with_simulated_names() {
        assert_eq!(Config::defaults_for(Sources::SIMULATED), Config::simulated());
        let real_obs = Sources { obs: Source::Real, zoom: Source::ByHand, ..Sources::SIMULATED };
        let config = Config::defaults_for(real_obs);
        assert_eq!(config.windows, Config::simulated().windows);
        assert_eq!((config.obs, config.zoom), (ObsConfig::default(), ZoomConfig::default()));
    }
}
