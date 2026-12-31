//! "Exportar" and "Importar" in Settings: a copy of the settings outside the folder of the app.

use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::config::{complete, Config};
use crate::storage;

/// Every file with settings has these parts, also the oldest ones.
const PARTS: [&str; 4] = ["displays", "obs", "windows", "zoom"];

/// What an exported file says, to fill the form with. Nothing is saved yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Backup {
    pub config: Config,
    /// What was not taken from the file and has to be looked at.
    pub notes: Vec<String>,
}

/// Writes the settings in a new file of the folder and returns which one. It leaves out the password of
/// OBS, because the file may end up on a USB drive or in a chat.
pub fn write(config: &Config, dir: &Path) -> io::Result<PathBuf> {
    let mut config = config.clone();
    config.obs.password.clear();
    let stamp = chrono::Local::now().format("%Y-%m-%d-%H%M%S");
    let path = dir.join(format!("control-av-configuracion-{stamp}.json"));
    storage::save_json(&path, &config)?;
    Ok(path)
}

pub fn read(text: &str, defaults: &Config, current: &Config) -> Result<Backup, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|_| "Ese archivo no se puede leer: está dañado o es de otro programa.")?;
    // Otherwise any file would be taken for settings that miss everything.
    if !PARTS.iter().all(|part| value.get(part).is_some_and(Value::is_object)) {
        return Err("Ese archivo no es una configuración exportada de Control AV.".into());
    }
    let mut config = complete(value, defaults)
        .ok_or("Ese archivo tiene valores que la app no entiende. Puede ser de una versión más nueva.")?;
    let mut notes = vec![];
    if config.obs.password.is_empty() {
        config.obs.password = current.obs.password.clone();
        if config.obs.password.is_empty() {
            notes.push("El archivo no lleva la contraseña de OBS. Si OBS la pide, escríbela.".into());
        }
    }
    // The file may come from another computer, and here the timer would be left without protection.
    if config.timer.absent && !current.timer.absent {
        config.timer.absent = false;
        notes.push(
            "El archivo dice que su equipo no tenía timer. Aquí no se aplicó: elige cuál es el timer, o marca la casilla si tampoco hay."
                .into(),
        );
    }
    config.check_valid().map_err(|problem| format!("La configuración de ese archivo no es válida: {problem}"))?;
    Ok(Backup { config, notes })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::storage::test_dir;

    fn with_password(password: &str) -> Config {
        let mut config = Config::simulated();
        config.obs.password = password.into();
        config
    }

    #[test]
    fn what_was_exported_comes_back_without_the_password() {
        let mut config = with_password("secreta");
        config.timing.step_seconds = 25;
        let path = write(&config, &test_dir()).unwrap();
        assert!(path.file_name().unwrap().to_str().unwrap().starts_with("control-av-configuracion-"));
        let text = fs::read_to_string(path).unwrap();
        assert!(!text.contains("secreta"));

        // The one of this computer stays.
        let backup = read(&text, &Config::default(), &with_password("otra")).unwrap();
        config.obs.password = "otra".into();
        assert_eq!(backup, Backup { config, notes: vec![] });
        let backup = read(&text, &Config::default(), &with_password("")).unwrap();
        assert!(backup.notes.len() == 1 && backup.notes[0].contains("contraseña"), "{:?}", backup.notes);
    }

    #[test]
    fn an_older_file_takes_the_defaults_for_what_it_misses() {
        let mut value = serde_json::to_value(Config::simulated()).unwrap();
        value.as_object_mut().unwrap().remove("timing");
        value["shortcuts"].as_object_mut().unwrap().remove("restore");
        let backup = read(&value.to_string(), &Config::default(), &Config::simulated()).unwrap();
        assert_eq!(backup.config, Config::simulated());
    }

    #[test]
    fn other_files_are_not_settings() {
        let read = |text: &str| read(text, &Config::default(), &Config::default()).unwrap_err();
        assert!(read("{ roto").contains("no se puede leer"));
        for text in ["{}", "[]", "3", r#"{"2026-W53":[["Ana"]]}"#, r#"{"displays":1,"obs":{},"windows":{},"zoom":{}}"#]
        {
            assert!(read(text).contains("no es una configuración"), "{text}");
        }
        assert!(read(r#"{"displays":{},"obs":{"port":"x"},"windows":{},"zoom":{}}"#).contains("no entiende"));
        let mut config = Config::simulated();
        config.timing.step_seconds = 0;
        assert!(read(&serde_json::to_string(&config).unwrap()).contains("entre 1 y 60"));
    }

    #[test]
    fn a_file_never_takes_the_protection_of_the_timer_away() {
        let mut absent = Config::simulated();
        absent.displays.monitors.timer.clear();
        absent.timer.program.clear();
        absent.timer.absent = true;
        let text = serde_json::to_string(&absent).unwrap();

        let backup = read(&text, &Config::default(), &with_password("otra")).unwrap();
        assert!(!backup.config.timer.absent);
        assert!(backup.notes.len() == 1 && backup.notes[0].contains("timer"), "{:?}", backup.notes);

        let mut here = with_password("otra");
        here.timer.absent = true;
        assert!(read(&text, &Config::default(), &here).unwrap().config.timer.absent, "this one has none either");
    }
}
