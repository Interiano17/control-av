//! What goes to the file of the day besides "Lo que ha hecho la app": how long things take, which app this
//! is, and a summary of what the app does by itself over and over.

use std::path::Path;

use super::*;
use crate::checks::Light;
use crate::log_file::{Kind, LogFile};

/// Between two summaries.
const SUMMARY: Duration = Duration::from_secs(10 * 60);

/// How long something that repeats takes.
#[derive(Default)]
struct Timing {
    count: u32,
    total: Duration,
    longest: Duration,
}

impl Timing {
    fn add(&mut self, took: Duration) {
        self.count += 1;
        self.total += took;
        self.longest = self.longest.max(took);
    }

    fn text(&self) -> String {
        match self.count {
            0 => "ninguna".into(),
            count => format!("{count}, promedio {}, máximo {}", seconds(self.total / count), seconds(self.longest)),
        }
    }
}

/// What was measured since the last summary.
pub(super) struct Measures {
    since: Instant,
    looks: Timing,
    readings: Timing,
    unanswered: u32,
}

impl Default for Measures {
    fn default() -> Self {
        Self { since: Instant::now(), looks: Timing::default(), readings: Timing::default(), unanswered: 0 }
    }
}

impl Measures {
    fn text(&self) -> String {
        format!(
            "Resumen de {} min. Revisiones automáticas: {}. Lecturas del panel de Zoom: {}. Lecturas que agotaron su tiempo: {}",
            (self.since.elapsed().as_secs() + 30) / 60,
            self.looks.text(),
            self.readings.text(),
            self.unanswered
        )
    }
}

fn seconds(took: Duration) -> String {
    format!("{:.3} s", took.as_secs_f64())
}

/// Which app this is, with its version.
pub(super) fn about(platform: &Platform) -> String {
    let kind = match (platform.trial, platform.sources.any_simulated()) {
        (true, false) => "versión de pruebas",
        (true, true) => "versión de pruebas, con partes simuladas",
        (false, true) => "app simulada",
        (false, false) => "app normal",
    };
    format!("versión {}, {kind}", env!("CARGO_PKG_VERSION"))
}

/// The file of this app, with its first line written.
pub(super) fn open_log(dir: &Path, platform: &Platform) -> LogFile {
    let log = LogFile::open(dir);
    log.write(Kind::Note, &format!("Se abrió la app: {}", about(platform)));
    log
}

impl Inner {
    /// Why a light turned red is only in the file: on screen it is under the light.
    pub(super) fn note_lights(&self, now: &Health) {
        for ((name, before), (_, light)) in self.health.lights().into_iter().zip(now.lights()) {
            if before == light {
                continue;
            }
            match light {
                Light::Ok => self.log_file.write(Kind::Note, &format!("Indicador {name}: listo")),
                Light::Problem { reason } => {
                    self.log_file.write(Kind::Note, &format!("Indicador {name}: con problema. {reason}"));
                }
                Light::ByHand => {}
            }
        }
    }

    pub(super) fn measure_reading(&mut self, reading: &preparing::Reading) {
        self.measures.readings.add(reading.took);
        if reading.ran_out_of_time() {
            self.measures.unanswered += 1;
        }
    }
}

impl Engine {
    pub fn log_file(&self) -> LogFile {
        self.log_file.clone()
    }

    pub(super) fn note_time(&self, what: &str, start: Instant, went_well: bool) {
        let failed = if went_well { "" } else { " (falló)" };
        self.log_file.write(Kind::Time, &format!("{what}: {}{failed}", seconds(start.elapsed())));
    }

    pub(super) fn measure_look(&self, start: Instant) {
        let summary = {
            let mut inner = self.inner();
            inner.measures.looks.add(start.elapsed());
            if inner.measures.since.elapsed() < SUMMARY {
                return;
            }
            std::mem::take(&mut inner.measures).text()
        };
        self.log_file.write(Kind::Time, &summary);
    }

    /// Without a file the app works the same, so it says so once. The notice stays while it lasts.
    pub(super) fn note_log_file(&self) {
        let problem = self.log_file.problem();
        {
            let mut inner = self.inner();
            if inner.warnings.log_file == problem {
                return;
            }
            if let Some(problem) = problem.as_ref().filter(|_| !inner.log_file_told) {
                inner.add_log(LogLevel::Error, problem);
                inner.log_file_told = true;
            }
            inner.warnings.log_file = problem;
        }
        self.emit();
    }

    /// The app is closing. Waits a moment for what is left to write.
    pub fn close_log(&self) {
        let summary = std::mem::take(&mut self.inner().measures).text();
        self.log_file.write(Kind::Time, &summary);
        self.log_file.write(Kind::Note, "Se cerró la app");
        self.log_file.flush();
    }
}
