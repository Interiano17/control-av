//! What the app does by itself every few seconds. A bug inside must not end it for good, nor go unnoticed.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::pin::pin;
use std::task::Poll;

use super::*;

/// With "abort" a bug would close the app in the middle of the meeting, and nothing here would work.
#[cfg(panic = "abort")]
compile_error!("the app needs panics to unwind");

const PROBLEM: &str = "La revisión automática falló. Los indicadores pueden no estar al día.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Routine {
    Look,
    Reconnect,
}

/// `None` if there is a bug inside. `log_file::note_panics` writes where. What was locked is released, and a
/// mutex of the engine left halfway is still used.
pub(super) async fn caught<T>(work: impl Future<Output = T>) -> Option<T> {
    let mut work = pin!(work);
    std::future::poll_fn(|context| match catch_unwind(AssertUnwindSafe(|| work.as_mut().poll(context))) {
        Ok(poll) => poll.map(Some),
        Err(_) => Poll::Ready(None),
    })
    .await
}

impl Inner {
    pub(super) fn automatic_problem(&self) -> Option<String> {
        (!self.broken.is_empty()).then(|| PROBLEM.into())
    }
}

impl Engine {
    /// The notice stays until the same thing ends well. One that a button cut short says nothing.
    pub(super) async fn automatic(&self, routine: Routine, work: impl Future<Output = ()>) {
        let presses = self.inner().presses;
        let went_well = caught(work).await.is_some();
        {
            let mut inner = self.inner();
            let was_broken = inner.broken.contains(&routine);
            if went_well != was_broken || (went_well && (inner.running.is_some() || inner.presses != presses)) {
                return;
            }
            if went_well {
                inner.broken.retain(|broken| *broken != routine);
                if inner.broken.is_empty() {
                    inner.add_log(LogLevel::Ok, "La revisión automática ya funciona");
                }
            } else {
                if inner.broken.is_empty() {
                    inner.add_log(LogLevel::Error, PROBLEM);
                }
                inner.broken.push(routine);
            }
        }
        self.emit();
    }
}
