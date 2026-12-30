//! The thread that asks Zoom things. A call can block while Zoom does not answer, so each one has a
//! time limit, and it runs on a thread of its own that keeps what the calls need ready.
//!
//! A slow Zoom must not get more work because of that: a call that nobody waits for anymore stops as soon as
//! it can (`given_up`), and the next one waits for it instead of asking Zoom at the same time. Only
//! a thread that stays blocked is left behind. It ends by itself when it is free.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::sync::oneshot;
use tokio::time::timeout;

use super::{PlatformError, Result};

/// A call that takes this many times its limit is blocked.
const BLOCKED_TIMES: u32 = 2;

pub type Job<T> = Box<dyn FnOnce(&T) + Send>;

struct Worker<T> {
    jobs: mpsc::Sender<Job<T>>,
    /// When the job in progress started.
    since: Arc<Mutex<Option<Instant>>>,
}

pub struct ZoomThread<T> {
    /// What the thread does from beginning to end: all the jobs, with what it keeps ready for them.
    serve: fn(mpsc::Receiver<Job<T>>),
    worker: Mutex<Option<Worker<T>>>,
}

/// Set when nobody waits for the action anymore.
pub struct GiveUp(pub Arc<AtomicBool>);

impl Drop for GiveUp {
    fn drop(&mut self) {
        self.0.store(true, Ordering::SeqCst);
    }
}

pub fn given_up(flag: &AtomicBool) -> Result<()> {
    if flag.load(Ordering::SeqCst) {
        return Err(other("La acción ya se había dado por fallida."));
    }
    Ok(())
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

fn stopped() -> PlatformError {
    other("La lectura de Zoom se detuvo. Inténtalo otra vez.")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl<T: 'static> ZoomThread<T> {
    pub fn new(serve: fn(mpsc::Receiver<Job<T>>)) -> Self {
        Self { serve, worker: Mutex::default() }
    }

    /// Runs `work` on the thread. It gets a flag to look at with `given_up` between one call to Zoom
    /// and the next, and always before changing something.
    pub async fn ask<R: Send + 'static>(
        &self,
        limit: Duration,
        work: impl FnOnce(&T, &AtomicBool) -> Result<R> + Send + 'static,
    ) -> Result<R> {
        let (answer, answered) = oneshot::channel();
        let flag = Arc::new(AtomicBool::new(false));
        let _waiting = GiveUp(flag.clone());
        self.send(limit, move |tools| {
            // If it had not started, it never will.
            if given_up(&flag).is_ok() {
                // A bug in one job does not take the thread with it, nor the jobs that wait.
                let done = catch_unwind(AssertUnwindSafe(|| work(tools, &flag)));
                let _ = answer.send(done.unwrap_or_else(|_| Err(stopped())));
            }
        })?;
        match timeout(limit, answered).await {
            Ok(answer) => answer.unwrap_or_else(|_| Err(stopped())),
            Err(_) => Err(PlatformError::NoAnswer(format!(
                "Zoom no respondió en {} segundos. Zoom o la computadora van muy lentos: espera un momento y vuelve a intentarlo.",
                limit.as_secs()
            ))),
        }
    }

    /// Gives the job to the thread, starting one if there is none or if it is blocked.
    fn send(&self, limit: Duration, job: impl FnOnce(&T) + Send + 'static) -> Result<()> {
        let mut worker = lock(&self.worker);
        let blocked =
            |worker: &Worker<T>| lock(&worker.since).is_some_and(|since| since.elapsed() >= limit * BLOCKED_TIMES);
        if worker.as_ref().is_none_or(blocked) {
            let (jobs, waiting) = mpsc::channel();
            let serve = self.serve;
            std::thread::Builder::new()
                .name("zoom-ui-automation".into())
                .spawn(move || serve(waiting))
                .map_err(|error| other(format!("No se pudo preparar la lectura de Zoom: {error}")))?;
            *worker = Some(Worker { jobs, since: Arc::default() });
        }
        let current = worker.as_ref().expect("there is one");
        let since = current.since.clone();
        let job: Job<T> = Box::new(move |tools| {
            *lock(&since) = Some(Instant::now());
            job(tools);
            *lock(&since) = None;
        });
        if current.jobs.send(job).is_err() {
            *worker = None;
            return Err(stopped());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use super::*;

    const LIMIT: Duration = Duration::from_millis(200);

    /// Its tool is which thread it is.
    fn thread() -> ZoomThread<std::thread::ThreadId> {
        ZoomThread::new(|jobs| {
            for job in jobs {
                job(&std::thread::current().id());
            }
        })
    }

    #[tokio::test]
    async fn a_reading_nobody_waits_for_stops_and_the_next_one_comes_after_it() {
        let zoom = thread();
        let (inside, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let looks = Arc::new(AtomicUsize::new(0));
        let slow = {
            let (inside, looks) = (inside.clone(), looks.clone());
            move |id: &std::thread::ThreadId, flag: &AtomicBool| {
                inside.fetch_add(1, Ordering::SeqCst);
                let read = (0..200).try_for_each(|_| {
                    looks.fetch_add(1, Ordering::SeqCst);
                    std::thread::sleep(Duration::from_millis(10));
                    given_up(flag)
                });
                inside.fetch_sub(1, Ordering::SeqCst);
                read.map(|()| *id)
            }
        };
        let error = zoom.ask(LIMIT, slow).await.unwrap_err();
        assert!(matches!(&error, PlatformError::NoAnswer(text) if text.contains("van muy lentos")), "{error}");

        let count = most.clone();
        let next = zoom.ask(LIMIT, move |id, _| {
            count.store(inside.load(Ordering::SeqCst), Ordering::SeqCst);
            Ok(*id)
        });
        next.await.unwrap();
        assert_eq!(most.load(Ordering::SeqCst), 0, "one at a time");
        assert!(looks.load(Ordering::SeqCst) < 100, "it stopped halfway");
    }

    #[tokio::test]
    async fn what_did_not_start_in_time_never_does() {
        let zoom = thread();
        let done = Arc::new(AtomicBool::new(false));
        let blocked = zoom.ask(LIMIT, |_, _| {
            std::thread::sleep(LIMIT * 3 / 2);
            Ok(())
        });
        let mark = done.clone();
        let late = zoom.ask(LIMIT / 2, move |_, _| {
            mark.store(true, Ordering::SeqCst);
            Ok(())
        });
        let (first, second) = tokio::join!(blocked, late);
        assert!(first.is_err() && second.is_err());
        zoom.ask(LIMIT, |_, _| Ok(())).await.unwrap();
        assert!(!done.load(Ordering::SeqCst));
    }

    #[tokio::test]
    async fn a_blocked_thread_is_left_behind() {
        let zoom = thread();
        let first = zoom.ask(LIMIT, |id, _| Ok(*id)).await.unwrap();
        let (_free, wait) = mpsc::channel::<()>();
        let blocked = zoom.ask(LIMIT, move |_, _| {
            let _ = wait.recv();
            Ok(())
        });
        assert!(blocked.await.is_err());
        assert!(zoom.ask(LIMIT, |id, _| Ok(*id)).await.is_err(), "it may still be only slow");
        tokio::time::sleep(LIMIT / 4).await;
        let another = zoom.ask(LIMIT, |id, _| Ok(*id)).await.unwrap();
        assert_ne!(first, another);
    }

    #[tokio::test]
    async fn a_job_that_breaks_does_not_stop_the_ones_after_it() {
        let zoom = thread();
        assert!(zoom.ask::<()>(LIMIT, |_, _| panic!("on purpose")).await.is_err());
        zoom.ask(LIMIT, |_, _| Ok(())).await.unwrap();
    }
}
