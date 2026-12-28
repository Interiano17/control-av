//! Small helpers to read and write JSON files without ever leaving a half-written one.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::de::DeserializeOwned;
use serde::Serialize;

pub enum Loaded<T> {
    Missing,
    Ok(T),
    /// The file exists but cannot be used. It must not be overwritten silently.
    Damaged,
}

pub fn load_json<T: DeserializeOwned>(path: &Path) -> Loaded<T> {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Loaded::Missing,
        Err(_) => return Loaded::Damaged,
    };
    // Windows editors may add a byte order mark.
    match serde_json::from_str(text.trim_start_matches('\u{feff}')) {
        Ok(value) => Loaded::Ok(value),
        Err(_) => Loaded::Damaged,
    }
}

pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(serde_json::to_string_pretty(value)?.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, path)
}

/// Moves a damaged file aside so its content can still be recovered by hand.
pub fn set_aside(path: &Path) -> io::Result<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S%3f");
    let target = path.with_extension(format!("damaged-{stamp}.json"));
    fs::rename(path, &target)?;
    Ok(target)
}

/// Writes over a file that cannot be used, and returns where its content was left. If the new one cannot be
/// written, everything stays as it was.
pub fn replace_unusable<T: Serialize>(path: &Path, value: &T) -> io::Result<PathBuf> {
    let copy = set_aside(path)?;
    if let Err(error) = save_json(path, value) {
        let _ = fs::rename(&copy, path);
        return Err(error);
    }
    Ok(copy)
}

#[cfg(test)]
pub fn test_dir() -> PathBuf {
    use std::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::temp_dir().join(format!(
        "control-av-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_that_cannot_be_replaced_stays_as_it_was() {
        let path = test_dir().join("algo.json");
        fs::write(&path, "{ roto").unwrap();
        // A folder where the new content goes first.
        fs::create_dir(path.with_extension("json.tmp")).unwrap();
        assert!(replace_unusable(&path, &1).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "{ roto");
    }
}
