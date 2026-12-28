//! What is true when a step ends may stop being true later: the projector closes, OBS shows something
//! else, somebody of the assignment leaves. While something is on the TVs it is looked at again and
//! again. It only warns: putting it back is up to the volunteer.

use tokio::time::Instant;

use super::preparing::read_people;
use super::*;
use crate::names::{follow, SlotStatus};
use crate::platform::PlatformError;

/// Between two looks at the TVs while the list of Zoom is being read, which may take long.
const TV_INTERVAL: Duration = Duration::from_secs(2);
/// A problem must still be there in another look. A window may be missing for a moment.
const CONFIRM: Duration = Duration::from_millis(1500);
/// Between two looks at the people of the assignment, when all of them fit in the panel of Zoom.
const PEOPLE: Duration = Duration::from_secs(15);
/// The same when the list has to move, which is to one person each time.
const PEOPLE_APART: Duration = Duration::from_secs(10);

/// Why the TVs, or the image for Zoom, may not be as they should.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TvProblem {
    pub text: String,
    /// The projector is missing and the app can open it, if the volunteer wants.
    pub can_open_projector: bool,
}

impl TvProblem {
    fn new(text: impl Into<String>) -> Self {
        Self { text: text.into(), can_open_projector: false }
    }

    /// The window that OBS shows is not there to be seen.
    pub fn empty(problem: &str) -> Self {
        Self::new(format!("Las teles pueden verse vacías. {problem}"))
    }
}

/// What must be on the TVs, only in the states where something other than the usual is there.
fn shown_in(state: &AppState) -> Option<TvSource> {
    match state {
        AppState::SpeakerOnTv => Some(TvSource::Speaker),
        AppState::ImageShown => Some(TvSource::JwLibrary),
        AppState::AssignmentLive => Some(TvSource::Assignment),
        AppState::Idle
        | AppState::AssignmentPreparing
        | AppState::ZoomEnded
        | AppState::Error { .. }
        | AppState::Interrupted { .. } => None,
    }
}

/// The first thing that is not as the step left it. An error means that it could not be known.
async fn look(context: &Context, source: TvSource) -> Result<Option<TvProblem>, PlatformError> {
    let obs = context.platform.obs.is_connected().await;
    // The projector is a window, so it can be seen without the connection to OBS.
    let (_, found) = context.projectors().await?;
    if let Some(problem) = projector_problem(&found, source, obs) {
        return Ok(Some(problem));
    }
    if !obs {
        return Err(PlatformError::ObsDisconnected);
    }
    let config = &context.config.obs;
    if !Step::ShowOnTv(source).verify(context).await? {
        return Ok(Some(TvProblem::new(format!(
            "OBS está mostrando otra cosa en las teles. En OBS, en la escena «{}», deja visible solo «{}».",
            config.projector_scene.trim(),
            config.sources.get(source)
        ))));
    }
    if let Err(problem) = tv_windows::check(&context.platform, &context.config, source).await {
        return Ok(Some(TvProblem::empty(&problem.to_string())));
    }
    // The TVs are fine, but the ones in Zoom see what our camera sends.
    if source == TvSource::JwLibrary && !Step::ImageScene.verify(context).await? {
        return Ok(Some(TvProblem::new(format!(
            "Los de Zoom ya no ven la imagen, porque OBS cambió de escena. En OBS, elige la escena «{}».",
            config.image_scene.trim()
        ))));
    }
    Ok(None)
}

fn projector_problem(found: &Projectors, source: TvSource, obs: bool) -> Option<TvProblem> {
    let what = match source {
        TvSource::Speaker => "al discursante",
        TvSource::JwLibrary => "la imagen",
        TvSource::Assignment => "la asignación",
    };
    match (found.on_tv.len(), found.elsewhere.as_slice()) {
        (1, _) => None,
        (0, []) if obs => Some(TvProblem {
            text: format!("El proyector de OBS se cerró. Puede que las teles ya no muestren {what}."),
            can_open_projector: true,
        }),
        (0, []) => Some(TvProblem::new(format!(
            "OBS y su proyector se cerraron. Puede que las teles ya no muestren {what}. Abre OBS, y aquí aparecerá \
             el botón para abrir el proyector."
        ))),
        (0, elsewhere) => Some(TvProblem::new(format!(
            "El proyector de OBS está en {}, y ninguno en las teles. Ciérralo (Esc sobre él), y aquí aparecerá el \
             botón para abrirlo en su lugar.",
            elsewhere.join(" y ")
        ))),
        (count, _) => Some(TvProblem::new(format!(
            "Hay {count} proyectores de OBS en las teles, y uno puede tapar al otro. Deja solo uno: cierra los \
             demás con Esc."
        ))),
    }
}

impl Engine {
    /// Raises the warning about the TVs, changes it, or takes it away.
    pub(super) async fn watch_tvs(&self) {
        // Two looks at the same time would count as one after the other.
        let Ok(_watching) = self.watching.try_lock() else { return };
        let (source, presses, context) = {
            let inner = self.inner();
            let source = shown_in(&inner.state);
            // With JW Library back on the TVs, only what the last button already warned about.
            if inner.running.is_some() || (source.is_none() && inner.tv_problem.is_none()) {
                return;
            }
            (source, inner.presses, self.context(inner.config.clone()))
        };
        let found = match source {
            Some(source) => {
                guarded(
                    async move { within(READ_LIMIT, look(&context, source)).await.map_err(|error| error.to_string()) },
                )
                .await
                .unwrap_or_else(|error| {
                    Some(TvProblem::new(format!("No se pudo comprobar qué se ve en las teles. {error}")))
                })
            }
            None => check_window(&context, TvSource::JwLibrary).await.err().map(|problem| TvProblem::empty(&problem)),
        };
        {
            let mut inner = self.inner();
            // A button may have been pressed while reading, and even be done already.
            if inner.running.is_some() || inner.presses != presses {
                return;
            }
            if found.is_none() {
                inner.tv_doubt = None;
            } else if inner.tv_problem.is_none() {
                let since = *inner.tv_doubt.get_or_insert_with(Instant::now);
                if since.elapsed() < CONFIRM {
                    return;
                }
            }
            if inner.tv_problem == found {
                return;
            }
            match &found {
                Some(problem) => inner.add_log(LogLevel::Error, &problem.text),
                None => inner.add_log(LogLevel::Ok, "Se resolvió el problema con las teles"),
            }
            inner.tv_problem = found;
        }
        self.emit();
    }

    /// Never ends. For the time that something else takes.
    pub(super) async fn keep_watching_tvs(&self) {
        loop {
            tokio::time::sleep(TV_INTERVAL).await;
            self.watch_tvs().await;
        }
    }

    /// Whether the people of the assignment on the TVs are still there with the camera on. A button
    /// stops it, as while preparing.
    pub(super) async fn watch_people(&self) {
        let mut roster = self.roster.lock().await;
        let mut interrupted = std::pin::pin!(self.interrupt.notified());
        // From now on, so that a button pressed right after the next check is not missed.
        interrupted.as_mut().enable();
        let Some(zoom) = &self.platform.zoom else { return };
        let (config, slots, live, preparation, presses) = {
            let inner = self.inner();
            let early = inner.people_due.is_some_and(|due| Instant::now() < due);
            // Each slot goes with its person: without them there is nobody to follow.
            let known = !inner.live.is_empty() && inner.live.len() == inner.slots.len();
            if inner.running.is_some() || inner.state != AppState::AssignmentLive || early || !known {
                return;
            }
            (inner.config.clone(), inner.slots.clone(), inner.live.clone(), inner.preparation, inner.presses)
        };
        let who = |people: &[Participant]| follow(&live, people);
        let read = tokio::select! {
            read = read_people(zoom.as_ref(), &config, preparation, &who, &mut roster) => read,
            () = &mut interrupted => return,
        };
        let wait = if roster.is_some() { PEOPLE_APART } else { PEOPLE };
        // Without a reading, what was known stays: nobody left just because Zoom does not answer.
        let (now, problem) = match read {
            Ok((list, problem)) => {
                let mut now = who(&list.people);
                if !list.complete() {
                    doubt_absences(&mut now);
                }
                (now, problem)
            }
            Err(error) => (slots.clone(), Some(error)),
        };
        let problem = problem.map(|error| error.to_string());
        let changed = {
            let mut inner = self.inner();
            if inner.running.is_some() || inner.presses != presses {
                return;
            }
            inner.people_due = Some(Instant::now() + wait);
            let changed = inner.slots != now || inner.people_problem != problem;
            for ((before, slot), person) in slots.iter().zip(&now).zip(&live) {
                inner.note_person(&person.name, &before.status, &slot.status);
            }
            if let Some(problem) = problem.as_ref().filter(|_| inner.people_problem != problem) {
                inner.add_log(LogLevel::Error, format!("No se pudo comprobar cómo sigue la asignación. {problem}"));
            }
            inner.slots = now;
            inner.people_problem = problem;
            changed
        };
        if changed {
            self.emit();
        }
    }
}

impl Inner {
    fn note_person(&mut self, name: &str, before: &SlotStatus, now: &SlotStatus) {
        if before == now {
            return;
        }
        match now {
            SlotStatus::Ready { .. } => {
                self.add_log(LogLevel::Ok, format!("{name} tiene otra vez la cámara encendida"))
            }
            SlotStatus::CameraOff { .. } => self.add_log(LogLevel::Error, format!("{name} apagó la cámara")),
            SlotStatus::NotFound => {
                self.add_log(LogLevel::Error, format!("{name} ya no aparece en Zoom con ese nombre"));
            }
            SlotStatus::OutOfSight => {
                self.add_log(LogLevel::Info, format!("La app no ve a {name} en la lista de Zoom"));
            }
            SlotStatus::Doubt { reason, .. } => {
                self.add_log(LogLevel::Info, format!("La app no puede comprobar la cámara de {name}. {reason}"));
            }
            // Only while preparing.
            SlotStatus::Searching | SlotStatus::Ambiguous { .. } | SlotStatus::SameAsOther { .. } => {}
        }
    }
}
