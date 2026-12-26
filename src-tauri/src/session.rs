//! What is going on, kept in a file while it lasts. If the app closes, the next time it opens it knows
//! that something was left halfway and who it had spotlighted.

use std::path::{Path, PathBuf};
use std::{fs, io};

use chrono::{DateTime, Local, SecondsFormat};
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::machine::state::Mode;
use crate::names::Candidate;
use crate::storage::{self, Loaded};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Session {
    pub during: Mode,
    /// Who the app spotlighted, or was about to.
    pub people: Vec<Candidate>,
    /// When the last button was pressed, in RFC 3339.
    pub since: String,
}

impl Session {
    pub fn now(during: Mode, people: Vec<Candidate>) -> Self {
        Self { during, people, since: Local::now().to_rfc3339_opts(SecondsFormat::Secs, false) }
    }
}

pub struct SessionFile {
    path: PathBuf,
}

impl SessionFile {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join("session.json") }
    }

    pub fn load(&self) -> Loaded<Session> {
        match storage::load_json::<Session>(&self.path) {
            Loaded::Ok(session) if DateTime::parse_from_rfc3339(&session.since).is_err() => Loaded::Damaged,
            loaded => loaded,
        }
    }

    pub fn save(&self, session: &Session) -> Result<(), String> {
        storage::save_json(&self.path, session).map_err(|error| {
            format!("No se pudo guardar lo que está en curso, y si la app se cierra no lo recordará: {error}")
        })
    }

    /// Nothing is going on any more. A damaged file is set aside only now: until then it must keep
    /// warning every time the app opens.
    pub fn clear(&self) -> Result<(), String> {
        let cleared = match self.load() {
            Loaded::Damaged => storage::set_aside(&self.path).map(|_| ()),
            _ => fs::remove_file(&self.path),
        };
        match cleared {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(format!(
                "No se pudo borrar lo que ya terminó, y al abrir la app otra vez dirá que sigue en curso: {error}"
            )),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_remembered_until_it_ends() {
        let file = SessionFile::new(&storage::test_dir());
        assert!(matches!(file.load(), Loaded::Missing));
        assert_eq!(file.clear(), Ok(()), "nothing to clear is fine");

        let session = Session::now(Mode::AssignmentLive, vec![Candidate { id: "a".into(), name: "Ana".into() }]);
        file.save(&session).unwrap();
        assert!(matches!(file.load(), Loaded::Ok(saved) if saved == session));

        file.clear().unwrap();
        assert!(matches!(file.load(), Loaded::Missing));
    }

    #[test]
    fn a_damaged_file_is_set_aside_only_at_the_end() {
        let no_date = r#"{ "during": "assignmentLive", "people": [], "since": "ayer" }"#;
        for text in ["", "{", no_date] {
            let dir = storage::test_dir();
            let file = SessionFile::new(&dir);
            fs::write(dir.join("session.json"), text).unwrap();
            assert!(matches!(file.load(), Loaded::Damaged), "{text}");
            assert!(matches!(file.load(), Loaded::Damaged), "{text}: it stays there");
            file.clear().unwrap();
            assert!(matches!(file.load(), Loaded::Missing), "{text}");
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "{text}: its content is kept");
        }
    }
}
