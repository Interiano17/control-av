//! A text file per day with what the app does, to know later what happened. It has everything in "Lo que ha
//! hecho la app", the technical details that nobody sees on screen, and how long things take. It may have
//! names of people, so it stays in this computer. It never has the password of OBS.
//!
//! Another thread writes it, so an action never waits for the disk.

use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, OnceLock};
use std::time::Duration;

use chrono::{DateTime, Local, NaiveDate};
use tokio::time::Instant;

const FOLDER: &str = "logs";
const PREFIX: &str = "control-av-";
const DAYS_KEPT: i64 = 30;
/// The same detail is not written again before this. Some would repeat every two seconds.
const REPEAT: Duration = Duration::from_secs(10 * 60);
/// How long the app waits, when it closes, for what is left to write.
const FLUSH_LIMIT: Duration = Duration::from_secs(2);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Note,
    Ok,
    Error,
    /// Only for whoever maintains the app.
    Detail,
    Time,
}

impl Kind {
    fn tag(self) -> &'static str {
        match self {
            Self::Note => "nota",
            Self::Ok => "listo",
            Self::Error => "error",
            Self::Detail => "detalle",
            Self::Time => "tiempo",
        }
    }
}

enum Message {
    Line(DateTime<Local>, Kind, String),
    Flush(mpsc::Sender<()>),
}

/// When a detail was written, and how many times it was left out since then.
type Repeats = HashMap<String, (Instant, u32)>;

#[derive(Clone)]
pub struct LogFile {
    folder: PathBuf,
    messages: mpsc::Sender<Message>,
    problem: Arc<Mutex<Option<String>>>,
    repeats: Arc<Mutex<Repeats>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl LogFile {
    /// Never fails: without a file the app works the same, and `problem` says why there is none.
    pub fn open(dir: &Path) -> Self {
        let folder = dir.join(FOLDER);
        let (messages, waiting) = mpsc::channel();
        let problem = Arc::<Mutex<Option<String>>>::default();
        let mut writer = Writer { folder: folder.clone(), today: None, problem: problem.clone() };
        let started = std::thread::Builder::new().name("log-file".into()).spawn(move || {
            delete_old(&writer.folder, Local::now().date_naive());
            for message in waiting {
                writer.take(message);
            }
        });
        if let Err(error) = started {
            *lock(&problem) = Some(explain(&error));
        }
        Self { folder, messages, problem, repeats: Arc::default() }
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    pub fn write(&self, kind: Kind, text: &str) {
        self.write_at(Local::now(), kind, text);
    }

    pub fn write_at(&self, when: DateTime<Local>, kind: Kind, text: &str) {
        let _ = self.messages.send(Message::Line(when, kind, text.into()));
    }

    /// Something technical. The same one is written only once in a while, with how many were left out.
    pub fn detail(&self, text: &str) {
        let now = Instant::now();
        let omitted = {
            let mut repeats = lock(&self.repeats);
            match repeats.get_mut(text) {
                Some((written, omitted)) if now - *written < REPEAT => {
                    *omitted += 1;
                    return;
                }
                known => {
                    let omitted = known.map_or(0, |(_, omitted)| *omitted);
                    repeats.retain(|_, (written, _)| now - *written < REPEAT);
                    repeats.insert(text.into(), (now, 0));
                    omitted
                }
            }
        };
        if omitted == 0 {
            self.write(Kind::Detail, text);
        } else {
            self.write(Kind::Detail, &format!("{text} (se repitió {omitted} veces antes de esta)"));
        }
    }

    /// Why the last line could not be written.
    pub fn problem(&self) -> Option<String> {
        lock(&self.problem).clone()
    }

    /// Waits until everything so far is written, but not forever.
    pub fn flush(&self) {
        let (done, written) = mpsc::channel();
        if self.messages.send(Message::Flush(done)).is_ok() {
            let _ = written.recv_timeout(FLUSH_LIMIT);
        }
    }
}

struct Writer {
    folder: PathBuf,
    today: Option<(NaiveDate, File)>,
    problem: Arc<Mutex<Option<String>>>,
}

impl Writer {
    fn take(&mut self, message: Message) {
        match message {
            Message::Line(when, kind, text) => {
                let result = self.append(when, kind, &text);
                if result.is_err() {
                    // The next line tries again from the beginning.
                    self.today = None;
                }
                *lock(&self.problem) = result.err().map(|error| explain(&error));
            }
            Message::Flush(done) => {
                let _ = done.send(());
            }
        }
    }

    fn append(&mut self, when: DateTime<Local>, kind: Kind, text: &str) -> io::Result<()> {
        let day = when.date_naive();
        let file = match &mut self.today {
            Some((open, file)) if *open == day => file,
            _ => {
                fs::create_dir_all(&self.folder)?;
                let file = OpenOptions::new().create(true).append(true).open(self.folder.join(file_name(day)))?;
                &mut self.today.insert((day, file)).1
            }
        };
        let text = text.replace("\r\n", " ").replace(['\r', '\n'], " ");
        file.write_all(format!("{} [{}] {text}\n", when.format("%H:%M:%S%.3f"), kind.tag()).as_bytes())
    }
}

fn explain(error: &io::Error) -> String {
    format!("No se pudo escribir el archivo de registro: {error}. La app funciona igual, pero no queda guardado lo que hace.")
}

fn file_name(day: NaiveDate) -> String {
    format!("{PREFIX}{}.txt", day.format("%Y-%m-%d"))
}

/// The day of a file, only if the app gave it that name.
fn day_of(name: &str) -> Option<NaiveDate> {
    let day = name.strip_prefix(PREFIX)?.strip_suffix(".txt")?;
    let day = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    (file_name(day) == name).then_some(day)
}

/// One that cannot be deleted now is tried again the next time the app opens.
fn delete_old(folder: &Path, today: NaiveDate) {
    let Ok(entries) = fs::read_dir(folder) else { return };
    for entry in entries.filter_map(Result::ok) {
        let old = entry.file_name().to_str().and_then(day_of).is_some_and(|day| (today - day).num_days() > DAYS_KEPT);
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

static SHARED: OnceLock<LogFile> = OnceLock::new();

/// From now on, `detail` writes in this one.
pub fn share(log: LogFile) {
    let _ = SHARED.set(log);
}

/// For the code that talks to other programs, which has no engine at hand. In development it also goes to
/// the console.
pub fn detail(text: &str) {
    if cfg!(debug_assertions) {
        eprintln!("{text}");
    }
    if let Some(log) = SHARED.get() {
        log.detail(text);
    }
}

/// Where a bug happened goes to the file too. The interface only says that something unexpected failed.
pub fn note_panics() {
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(log) = SHARED.get() {
            log.detail(&format!("error interno: {info}"));
        }
        before(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::test_dir;
    use chrono::TimeZone;

    fn read(log: &LogFile, dir: &Path, day: NaiveDate) -> String {
        log.flush();
        fs::read_to_string(dir.join(FOLDER).join(file_name(day))).unwrap_or_default()
    }

    fn at(day: u32, hour: u32) -> DateTime<Local> {
        Local.with_ymd_and_hms(2026, 12, day, hour, 3, 12).unwrap()
    }

    #[test]
    fn each_line_goes_to_the_file_of_its_day() {
        let dir = test_dir();
        let log = LogFile::open(&dir);
        log.write_at(at(27, 23), Kind::Ok, "Mostrar imagen");
        log.write_at(at(28, 0), Kind::Error, "Falló:\r\nalgo\nmás");
        assert_eq!(read(&log, &dir, at(27, 0).date_naive()), "23:03:12.000 [listo] Mostrar imagen\n");
        assert_eq!(read(&log, &dir, at(28, 0).date_naive()), "00:03:12.000 [error] Falló: algo más\n");
        assert_eq!(log.problem(), None);
    }

    #[test]
    fn opening_again_the_same_day_adds_to_the_file() {
        let dir = test_dir();
        for text in ["primera", "segunda"] {
            let log = LogFile::open(&dir);
            log.write_at(at(28, 9), Kind::Note, text);
            log.flush();
        }
        let text = read(&LogFile::open(&dir), &dir, at(28, 0).date_naive());
        assert_eq!(text, "09:03:12.000 [nota] primera\n09:03:12.000 [nota] segunda\n");
    }

    #[test]
    fn only_old_files_of_the_app_are_deleted() {
        let dir = test_dir();
        let day = |ago: i64| file_name(Local::now().date_naive() - chrono::Duration::days(ago));
        let folder = dir.join(FOLDER);
        fs::create_dir_all(&folder).unwrap();
        let kept = [
            day(30),
            day(0),
            "control-av-2020-01-01.log".into(),
            "control-av-2020-1-1.txt".into(),
            "control-av-2020-01-01 (copia).txt".into(),
            "notas-2020-01-01.txt".into(),
        ];
        for name in kept.iter().chain([&day(31), &"control-av-2020-01-01.txt".to_string()]) {
            fs::write(folder.join(name), "algo").unwrap();
        }
        LogFile::open(&dir).flush();
        let mut left: Vec<String> =
            fs::read_dir(&folder).unwrap().map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        left.sort();
        let mut kept = kept.to_vec();
        kept.sort();
        assert_eq!(left, kept);
    }

    #[test]
    fn a_file_that_cannot_be_written_is_explained_until_it_can() {
        let dir = test_dir();
        // A file where the folder goes.
        fs::write(dir.join(FOLDER), "").unwrap();
        let log = LogFile::open(&dir);
        log.write(Kind::Note, "se pierde");
        log.flush();
        assert!(log.problem().unwrap().contains("La app funciona igual"));

        fs::remove_file(dir.join(FOLDER)).unwrap();
        log.write_at(at(28, 9), Kind::Note, "ya se puede");
        assert!(read(&log, &dir, at(28, 0).date_naive()).contains("ya se puede"));
        assert_eq!(log.problem(), None);
    }

    #[tokio::test(start_paused = true)]
    async fn a_detail_that_repeats_is_written_once_in_a_while() {
        let dir = test_dir();
        let log = LogFile::open(&dir);
        for _ in 0..5 {
            log.detail("windows: acceso denegado");
            log.detail("obs: otra cosa");
        }
        tokio::time::advance(REPEAT).await;
        log.detail("windows: acceso denegado");
        let text = read(&log, &dir, Local::now().date_naive());
        assert_eq!(text.matches("windows: acceso denegado").count(), 2, "{text}");
        assert_eq!(text.matches("obs: otra cosa").count(), 1, "{text}");
        assert!(text.contains("[detalle] windows: acceso denegado (se repitió 4 veces antes de esta)"), "{text}");
    }

    #[test]
    fn what_the_console_showed_goes_to_the_shared_file() {
        let dir = test_dir();
        let log = LogFile::open(&dir);
        share(log.clone());
        detail("shortcuts: F1: ya está en uso");
        note_panics();
        let _ = std::thread::spawn(|| panic!("algo que nunca debía pasar")).join();
        let text = read(&log, &dir, Local::now().date_naive());
        assert!(text.contains("[detalle] shortcuts: F1: ya está en uso"), "{text}");
        assert!(text.contains("[detalle] error interno: ") && text.contains("algo que nunca debía pasar"), "{text}");
        assert!(text.contains("log_file.rs"), "it says where: {text}");
    }
}
