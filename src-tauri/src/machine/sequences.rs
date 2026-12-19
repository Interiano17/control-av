//! The steps behind each button. A step acts and then checks that it really worked.

use std::future::Future;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::time::{sleep, timeout, Instant};

use super::state::Action;
use crate::config::{Config, WindowPattern, ZoomWindow};
use crate::names::{same_name, Candidate};
use crate::platform::{Display, Participant, Placement, Platform, PlatformError, Result, WindowRef, ZoomController};

const VERIFY_INTERVAL: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    RaiseSpeaker,
    RaiseJwMedia,
    TvScene,
    WebcamScene,
    SpotlightOwn,
    UnspotlightOwn,
    RememberZoomWindow,
    SpotlightAssignee(usize),
    ZoomWindowToTv,
    UnspotlightAssignees,
    ZoomWindowBack,
    UnspotlightAll,
}

/// Steps of a button, in order. `people` is how many take part in the assignment.
pub fn steps(action: Action, people: usize) -> Vec<Step> {
    match action {
        Action::PutSpeaker => vec![Step::RaiseSpeaker],
        Action::ShowImage => vec![Step::RaiseJwMedia, Step::TvScene, Step::SpotlightOwn],
        Action::HideImage => vec![Step::UnspotlightOwn, Step::WebcamScene, Step::RaiseSpeaker],
        Action::EndSpeech => vec![Step::RaiseJwMedia],
        Action::StartAssignment => {
            let mut steps = vec![Step::RememberZoomWindow];
            steps.extend((0..people).map(Step::SpotlightAssignee));
            steps.push(Step::ZoomWindowToTv);
            steps
        }
        Action::EndAssignment => vec![Step::UnspotlightAssignees, Step::ZoomWindowBack, Step::RaiseJwMedia],
        // The TVs go first: they are what everybody is looking at.
        Action::Restore => vec![Step::RaiseJwMedia, Step::UnspotlightAll, Step::WebcamScene, Step::ZoomWindowBack],
        Action::PrepareAssignment | Action::CancelAssignment | Action::ConfirmManual => vec![],
    }
}

const BY_HAND: &str = "La app todavía no controla Zoom. Ese paso se hace a mano.";

/// Everything a step needs, frozen when the button is pressed.
#[derive(Clone)]
pub struct Context {
    pub platform: Platform,
    pub config: Config,
    pub assignees: Vec<Candidate>,
    /// Where the Zoom window was before moving it to the TVs.
    pub zoom_placement: Arc<Mutex<Option<Placement>>>,
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

fn not_configured(what: &str) -> PlatformError {
    other(format!("Falta indicar en Configuración: {what}."))
}

impl Step {
    pub fn label(self, context: &Context) -> String {
        match self {
            Step::RaiseSpeaker => "Poner al discursante en las teles".into(),
            Step::RaiseJwMedia => "Poner JW Library en las teles".into(),
            Step::TvScene => "Cambiar OBS a la escena de las teles".into(),
            Step::WebcamScene => "Regresar OBS a la escena de la cámara".into(),
            Step::SpotlightOwn => "Destacar nuestra cámara en Zoom".into(),
            Step::UnspotlightOwn => "Quitar el destacado de nuestra cámara en Zoom".into(),
            Step::RememberZoomWindow => "Anotar dónde está la ventana de Zoom".into(),
            Step::SpotlightAssignee(index) => {
                let name = context.assignees.get(index).map_or("", |person| person.name.as_str());
                format!("Destacar en Zoom a {name}")
            }
            Step::ZoomWindowToTv => "Poner la ventana de Zoom en las teles".into(),
            Step::UnspotlightAssignees => "Quitar los destacados en Zoom".into(),
            Step::ZoomWindowBack => "Regresar la ventana de Zoom a su lugar".into(),
            Step::UnspotlightAll => "Quitar los destacados en Zoom".into(),
        }
    }

    /// What to do in Zoom when the app does not control it, or `None` if this step is not about Zoom.
    pub fn zoom_task(self) -> Option<&'static str> {
        match self {
            Step::SpotlightOwn => Some("destaca nuestra cámara."),
            Step::UnspotlightOwn => Some("quita el destacado de nuestra cámara."),
            Step::SpotlightAssignee(_) => Some("destaca a quienes participan."),
            Step::UnspotlightAssignees | Step::UnspotlightAll => {
                Some("si alguien sigue destacado, quítale el destacado.")
            }
            Step::RaiseSpeaker
            | Step::RaiseJwMedia
            | Step::TvScene
            | Step::WebcamScene
            | Step::RememberZoomWindow
            | Step::ZoomWindowToTv
            | Step::ZoomWindowBack => None,
        }
    }

    /// Runs the step and checks its effect. The error is a message for the volunteer.
    pub async fn run(self, context: &Context) -> std::result::Result<(), String> {
        let limit = Duration::from_secs(context.config.timing.step_seconds.into());
        match timeout(limit, self.act(context)).await {
            Err(_) => return Err(format!("No hubo respuesta después de {} segundos.", limit.as_secs())),
            Ok(Err(error)) => return Err(error.to_string()),
            Ok(Ok(())) => {}
        }

        let limit = Duration::from_secs(context.config.timing.verify_seconds.into());
        let deadline = Instant::now() + limit;
        loop {
            let reason = match timeout(limit, self.verify(context)).await {
                Ok(Ok(true)) => return Ok(()),
                Ok(Ok(false)) => "Se intentó, pero el cambio no se ve.".to_string(),
                Ok(Err(error)) => format!("No se pudo comprobar el resultado. {error}"),
                Err(_) => "No se pudo comprobar el resultado: no hubo respuesta.".to_string(),
            };
            if Instant::now() >= deadline {
                return Err(reason);
            }
            sleep(VERIFY_INTERVAL).await;
        }
    }

    async fn act(self, context: &Context) -> Result<()> {
        match self {
            Step::RaiseSpeaker => context.raise_on_tv(&context.config.windows.zoom_second, SECOND_ZOOM).await,
            Step::RaiseJwMedia => context.raise_on_tv(&context.config.windows.jw_media, JW_MEDIA).await,
            Step::TvScene => context.set_scene(&context.config.obs.tv_scene, "escena de las teles en OBS").await,
            Step::WebcamScene => {
                context.set_scene(&context.config.obs.webcam_scene, "escena de la cámara en OBS").await
            }
            Step::SpotlightOwn => context.zoom()?.spotlight(&context.own().await?.id).await,
            Step::UnspotlightOwn => {
                let own = context.own().await?;
                context.unspotlight(|person| person.id == own.id).await
            }
            Step::RememberZoomWindow => {
                let window = context.window(context.assignment_pattern(), ZOOM_WINDOW).await?;
                let placement = context.platform.windows.placement(&window).await?;
                *context.saved() = Some(placement);
                Ok(())
            }
            Step::SpotlightAssignee(index) => {
                let person = context.assignee(index)?;
                if index == 0 {
                    context.zoom()?.spotlight(&person.id).await
                } else {
                    context.zoom()?.add_spotlight(&person.id).await
                }
            }
            Step::ZoomWindowToTv => {
                let display = context.tv().await?;
                let window = context.window(context.assignment_pattern(), ZOOM_WINDOW).await?;
                context.platform.windows.move_to(&window, &display).await
            }
            Step::UnspotlightAssignees => context.unspotlight(|person| context.is_assignee(person)).await,
            Step::ZoomWindowBack => context.zoom_window_back().await,
            Step::UnspotlightAll => {
                if !context.zoom()?.in_meeting().await? {
                    return Ok(());
                }
                context.unspotlight(|person| context.is_assignee(person) || context.is_own(person)).await
            }
        }
    }

    async fn verify(self, context: &Context) -> Result<bool> {
        match self {
            Step::RaiseSpeaker => context.on_top_of_tv(&context.config.windows.zoom_second, SECOND_ZOOM).await,
            Step::RaiseJwMedia => context.on_top_of_tv(&context.config.windows.jw_media, JW_MEDIA).await,
            Step::TvScene => Ok(context.platform.obs.current_scene().await? == context.config.obs.tv_scene),
            Step::WebcamScene => Ok(context.platform.obs.current_scene().await? == context.config.obs.webcam_scene),
            Step::SpotlightOwn => Ok(context.own().await?.spotlighted),
            Step::UnspotlightOwn => Ok(!context.own().await?.spotlighted),
            Step::RememberZoomWindow => Ok(context.saved().is_some()),
            Step::SpotlightAssignee(index) => {
                // With two people, the first one must still be there after adding the second.
                let people = context.zoom()?.participants().await?;
                Ok(context.assignees[..=index]
                    .iter()
                    .all(|wanted| people.iter().any(|person| person.id == wanted.id && person.spotlighted)))
            }
            Step::ZoomWindowToTv => context.on_top_of_tv(context.assignment_pattern(), ZOOM_WINDOW).await,
            Step::UnspotlightAssignees => {
                let people = context.zoom()?.participants().await?;
                Ok(!people.iter().any(|person| person.spotlighted && context.is_assignee(person)))
            }
            Step::ZoomWindowBack => {
                let Some(saved) = context.saved().clone() else { return Ok(true) };
                let window = context.window(context.assignment_pattern(), ZOOM_WINDOW).await?;
                Ok(context.platform.windows.placement(&window).await? == saved)
            }
            Step::UnspotlightAll => {
                if !context.zoom()?.in_meeting().await? {
                    return Ok(true);
                }
                let people = context.zoom()?.participants().await?;
                Ok(!people
                    .iter()
                    .any(|person| person.spotlighted && (context.is_assignee(person) || context.is_own(person))))
            }
        }
    }
}

const SECOND_ZOOM: &str = "segunda ventana de Zoom";
const ZOOM_WINDOW: &str = "ventana de Zoom";
const JW_MEDIA: &str = "ventana multimedia de JW Library";

impl Context {
    fn zoom(&self) -> Result<&Arc<dyn ZoomController>> {
        zoom_of(&self.platform)
    }

    fn saved(&self) -> std::sync::MutexGuard<'_, Option<Placement>> {
        self.zoom_placement.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn assignment_pattern(&self) -> &WindowPattern {
        match self.config.zoom.assignment_window {
            ZoomWindow::Main => &self.config.windows.zoom_main,
            ZoomWindow::Second => &self.config.windows.zoom_second,
        }
    }

    async fn tv(&self) -> Result<Display> {
        let displays = &self.config.displays;
        if displays.tv == displays.timer {
            return Err(other("La pantalla de las teles está configurada igual que la del timer."));
        }
        let found = self.platform.displays.list().await?.into_iter().find(|display| display.index == displays.tv);
        found.ok_or_else(|| other(format!("No se encontró la pantalla de las teles (pantalla {}).", displays.tv)))
    }

    async fn window(&self, pattern: &WindowPattern, what: &str) -> Result<WindowRef> {
        if pattern.is_empty() {
            return Err(not_configured(what));
        }
        self.platform.windows.find(pattern).await?.ok_or_else(|| PlatformError::WindowNotFound(what.into()))
    }

    async fn raise_on_tv(&self, pattern: &WindowPattern, what: &str) -> Result<()> {
        let display = self.tv().await?;
        let window = self.window(pattern, what).await?;
        // Windows stay fixed on the TVs. Raising one that is elsewhere could cover another screen.
        if self.platform.windows.placement(&window).await?.display != display.index {
            return Err(other(format!("La {what} no está en la pantalla de las teles. Muévela ahí primero.")));
        }
        self.platform.windows.raise(&window).await
    }

    async fn on_top_of_tv(&self, pattern: &WindowPattern, what: &str) -> Result<bool> {
        let window = self.window(pattern, what).await?;
        let top = self.platform.windows.topmost_on(&self.tv().await?).await?;
        Ok(top.is_some_and(|top| top.id == window.id))
    }

    async fn zoom_window_back(&self) -> Result<()> {
        let saved = self.saved().clone();
        let pattern = self.assignment_pattern();
        if let Some(placement) = saved {
            let window = self.window(pattern, ZOOM_WINDOW).await?;
            return self.platform.windows.restore(&window, &placement).await;
        }
        // Nothing was moved by the app. Only the main window can be out of place on the TVs.
        if self.config.zoom.assignment_window == ZoomWindow::Main && !pattern.is_empty() {
            if let Some(window) = self.platform.windows.find(pattern).await? {
                if self.platform.windows.placement(&window).await?.display == self.config.displays.tv {
                    return Err(other("La app no sabe dónde estaba la ventana de Zoom. Muévela a mano."));
                }
            }
        }
        Ok(())
    }

    async fn set_scene(&self, scene: &str, what: &str) -> Result<()> {
        if scene.trim().is_empty() {
            return Err(not_configured(what));
        }
        self.platform.obs.set_scene(scene).await
    }

    fn assignee(&self, index: usize) -> Result<&Candidate> {
        self.assignees.get(index).ok_or_else(|| other("Falta elegir a la persona."))
    }

    fn is_assignee(&self, person: &Participant) -> bool {
        self.assignees.iter().any(|assignee| assignee.id == person.id)
    }

    fn is_own(&self, person: &Participant) -> bool {
        same_name(&person.name, &self.config.zoom.own_name)
    }

    async fn own(&self) -> Result<Participant> {
        own_participant(&self.platform, &self.config).await
    }

    /// Removes the spotlights that are still on. Ones already removed by hand are fine.
    async fn unspotlight(&self, belongs: impl Fn(&Participant) -> bool) -> Result<()> {
        let zoom = self.zoom()?;
        for person in zoom.participants().await? {
            if person.spotlighted && belongs(&person) {
                zoom.remove_spotlight(&person.id).await?;
            }
        }
        Ok(())
    }
}

fn zoom_of(platform: &Platform) -> Result<&Arc<dyn ZoomController>> {
    platform.zoom.as_ref().ok_or_else(|| other(BY_HAND))
}

/// This laptop in the participants list.
pub async fn own_participant(platform: &Platform, config: &Config) -> Result<Participant> {
    let name = config.zoom.own_name.trim();
    if name.is_empty() {
        return Err(not_configured("nombre de esta laptop en Zoom"));
    }
    let mut found = zoom_of(platform)?.participants().await?.into_iter().filter(|person| same_name(&person.name, name));
    match (found.next(), found.next()) {
        (Some(own), None) => Ok(own),
        (Some(_), Some(_)) => Err(other(format!("Hay más de un participante llamado \"{name}\" en Zoom."))),
        (None, _) => Err(PlatformError::ParticipantNotFound(format!("\"{name}\""))),
    }
}

/// Reads must not hang the app either.
pub async fn within<T>(limit: Duration, read: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(limit, read).await.unwrap_or_else(|_| Err(other("No hubo respuesta.")))
}
