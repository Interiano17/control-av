//! "Revisar sistema", and how it gives way to an action. "Leer participantes" follows the same rules.

use tokio::sync::MutexGuard as Turn;

use super::*;

/// What an action waits, at most, for a menu of Zoom to close. Opening one and closing it takes up to 2 s each.
const SETTLE_LIMIT: Duration = Duration::from_secs(4);

impl Engine {
    /// Only one looks at a time, and never during an action. Ask for `interrupt` before this, so that an
    /// action that starts right after is noticed.
    pub(super) fn start_looking(&self) -> Result<Turn<'_, ()>, String> {
        let turn = self.checking.try_lock().map_err(|_| "Ya hay una revisión en curso. Espera a que termine.")?;
        if self.inner().busy() {
            return Err("Espera a que termine la acción en curso.".into());
        }
        Ok(turn)
    }

    /// An action was pressed. What was only looking stops, and the action waits for it: no menu of Zoom
    /// stays open, and the list is not moving when the first step starts.
    pub(super) async fn stop_looking(&self) {
        self.interrupt.notify_waiters();
        if self.checking.try_lock().is_ok() {
            return;
        }
        self.emit();
        let stopped = async {
            let _turn = self.checking.lock().await;
            if let Some(zoom) = &self.platform.zoom {
                zoom.settle().await;
            }
        };
        if tokio::time::timeout(SETTLE_LIMIT, stopped).await.is_err() {
            self.log_file.detail("checking: the check did not stop in time, and the action started anyway");
        }
    }

    /// Reports each result as soon as it is there. `Err` means that it did not start, or that there is a bug in it.
    pub async fn check_system(&self, report: impl Fn(&SystemCheck) + Send + Sync) -> Result<(), String> {
        let mut interrupted = std::pin::pin!(self.interrupt.notified());
        interrupted.as_mut().enable();
        let turn = self.start_looking()?;
        let start = Instant::now();
        let done = caught(self.look_at_everything(interrupted, &report)).await.ok_or(UNEXPECTED)?;
        drop(turn);
        if done {
            self.note_time("Revisar sistema", start, true);
            self.refresh().await;
        } else {
            self.log_file.write(Kind::Note, "«Revisar sistema» se detuvo porque empezó una acción");
        }
        Ok(())
    }

    /// `false` if an action stopped it.
    async fn look_at_everything(
        &self,
        interrupted: impl Future<Output = ()>,
        report: &(dyn Fn(&SystemCheck) + Send + Sync),
    ) -> bool {
        let mut progress = Progress::new("Títulos de las ventanas", report);
        // If the app has just opened, the windows may still have their old title. It is not cut halfway, so a
        // title that was changed is always noted.
        self.name_windows().await;
        let config = self.config();
        let done = tokio::select! {
            biased;
            () = interrupted => false,
            () = checks::check_system(&self.platform, &config, &mut progress) => true,
        };
        progress.enter(if done { CheckStage::Done } else { CheckStage::Stopped });
        self.inner().last_check = Some((chrono::Local::now(), progress.check));
        done
    }
}
