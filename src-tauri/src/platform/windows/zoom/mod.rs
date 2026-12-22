//! The real Zoom, read with UI Automation. What the panel means is decided in `platform::zoom_panel`;
//! here it is only read.
//!
//! UI Automation needs COM, and a call can block while Zoom does not answer. So it runs on a thread
//! of its own that keeps COM ready, and each reading has a time limit. A thread that did not answer
//! in time is left behind: it ends by itself when it is free, and the next reading starts another one.

mod tree;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::Duration;

use async_trait::async_trait;
use tokio::sync::oneshot;
use tokio::time::timeout;
use uiautomation::UIAutomation;

use crate::config::Config;
use crate::platform::zoom_panel;
use crate::platform::{Displays, Participant, PlatformError, Result, WindowManager, ZoomController};

/// Less than the limit of the reads that wait for it, so this one gives the reason.
const READ_LIMIT: Duration = Duration::from_secs(4);

type Automation = std::result::Result<UIAutomation, String>;
type Job = Box<dyn FnOnce(&Automation) + Send>;

struct Worker {
    jobs: mpsc::Sender<Job>,
    /// Tells this thread apart from the ones that come after it.
    number: u64,
}

pub struct UiaZoom {
    windows: Arc<dyn WindowManager>,
    displays: Arc<dyn Displays>,
    worker: Mutex<Option<Worker>>,
    /// Threads started so far.
    started: AtomicU64,
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Until it is answered, dropping it leaves the thread behind.
struct Waiting<'a> {
    zoom: &'a UiaZoom,
    number: u64,
    abandoned: Arc<AtomicBool>,
    answered: bool,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        if self.answered {
            return;
        }
        // If it had not started, it never will.
        self.abandoned.store(true, Ordering::SeqCst);
        let mut worker = lock(&self.zoom.worker);
        if worker.as_ref().is_some_and(|worker| worker.number == self.number) {
            *worker = None;
        }
    }
}

impl UiaZoom {
    pub fn new(windows: Arc<dyn WindowManager>, displays: Arc<dyn Displays>) -> Self {
        Self { windows, displays, worker: Mutex::default(), started: AtomicU64::new(0) }
    }

    /// Gives the job to the thread, starting one if there is none.
    fn send(&self, job: Job) -> Result<u64> {
        let mut worker = lock(&self.worker);
        if worker.is_none() {
            let (jobs, waiting) = mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("zoom-ui-automation".into())
                .spawn(move || {
                    // It also starts COM on this thread.
                    let automation = UIAutomation::new().map_err(|error| error.to_string());
                    for job in waiting {
                        job(&automation);
                    }
                })
                .map_err(|error| other(format!("No se pudo preparar la lectura de Zoom: {error}")))?;
            let number = self.started.fetch_add(1, Ordering::SeqCst) + 1;
            *worker = Some(Worker { jobs, number });
        }
        let current = worker.as_ref().expect("there is one");
        let number = current.number;
        if current.jobs.send(job).is_err() {
            *worker = None;
            return Err(other("La lectura de Zoom se detuvo. Inténtalo otra vez."));
        }
        Ok(number)
    }

    async fn on_zoom<T: Send + 'static>(
        &self,
        work: impl FnOnce(&UIAutomation) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let (answer, answered) = oneshot::channel();
        let abandoned = Arc::new(AtomicBool::new(false));
        let skip = abandoned.clone();
        let job: Job = Box::new(move |automation| {
            if skip.load(Ordering::SeqCst) {
                return;
            }
            let result = match automation {
                Ok(automation) => work(automation),
                Err(error) => Err(other(format!("Windows no dejó usar UI Automation: {error}"))),
            };
            let _ = answer.send(result);
        });
        let number = self.send(job)?;
        let mut waiting = Waiting { zoom: self, number, abandoned, answered: false };
        let result = match timeout(READ_LIMIT, answered).await {
            Ok(Ok(result)) => result,
            Ok(Err(_)) => Err(other("La lectura de Zoom se detuvo. Inténtalo otra vez.")),
            Err(_) => return Err(other("Zoom no respondió a tiempo. Revisa que no esté congelado.")),
        };
        waiting.answered = true;
        result
    }
}

const NOT_YET: &str = "La app todavía no destaca en Zoom. Hazlo a mano.";

#[async_trait]
impl ZoomController for UiaZoom {
    async fn in_meeting(&self, config: &Config) -> Result<bool> {
        let pattern = zoom_panel::meeting_pattern(config)?;
        Ok(!self.windows.find_all(&pattern).await?.is_empty())
    }

    async fn participants(&self, config: &Config) -> Result<Vec<Participant>> {
        let panel = zoom_panel::locate(self.windows.as_ref(), self.displays.as_ref(), config, true).await?;
        let tree = self.on_zoom(move |automation| tree::read(automation, panel.id)).await?;
        zoom_panel::participants(&tree, &config.zoom)
    }

    async fn spotlight(&self, _id: &str) -> Result<()> {
        Err(other(NOT_YET))
    }

    async fn add_spotlight(&self, _id: &str) -> Result<()> {
        Err(other(NOT_YET))
    }

    async fn remove_spotlight(&self, _id: &str) -> Result<()> {
        Err(other(NOT_YET))
    }
}
