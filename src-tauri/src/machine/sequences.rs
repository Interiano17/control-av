//! The steps behind each button. A step acts and then checks that it really worked.

use std::future::Future;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use tokio::time::{sleep, timeout, Instant};

use super::jw_windows::{media_window, JW_MEDIA_MISSING};
use super::state::Action;
use crate::config::{Config, TimingConfig, TvSource, WindowRole};
use crate::names::Candidate;
use crate::platform::timer_guard::TimerGuard;
use crate::platform::zoom_panel::usable;
use crate::platform::zoom_search::Wanted;
use crate::platform::{Display, Participant, Platform, PlatformError, Result, WindowRef, ZoomController};

const VERIFY_INTERVAL: Duration = Duration::from_millis(150);
/// Looks at Zoom before saying that a change is not there. A slow one spends the whole time in the first.
const ZOOM_LOOKS: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Leaves the projector open on the TVs, opening it if it is missing.
    OpenProjector,
    ShowOnTv(TvSource),
    ImageScene,
    WebcamScene,
    SpotlightOwn,
    UnspotlightOwn,
    SpotlightAssignee(usize),
    UnspotlightAssignees,
    UnspotlightAll,
    CloseProjector,
    RaiseJwMedia,
}

/// Steps of a button, in order. `people` is how many take part in the assignment. The ones of `Retry` are
/// what was left of the button that failed.
pub fn steps(action: Action, people: usize) -> Vec<Step> {
    use Step::{OpenProjector, ShowOnTv};
    use TvSource::{Assignment, JwLibrary, Speaker};
    match action {
        Action::PutSpeaker => vec![OpenProjector, ShowOnTv(Speaker)],
        Action::ShowImage => vec![OpenProjector, ShowOnTv(JwLibrary), Step::ImageScene, Step::SpotlightOwn],
        Action::HideImage => vec![Step::UnspotlightOwn, Step::WebcamScene, OpenProjector, ShowOnTv(Speaker)],
        Action::EndSpeech => vec![OpenProjector, ShowOnTv(JwLibrary)],
        Action::StartAssignment => {
            let mut steps: Vec<Step> = (0..people).map(Step::SpotlightAssignee).collect();
            steps.extend([OpenProjector, ShowOnTv(Assignment)]);
            steps
        }
        // To end something the TVs go first: they are what everybody is looking at.
        Action::EndAssignment => vec![OpenProjector, ShowOnTv(JwLibrary), Step::UnspotlightAssignees],
        Action::Restore => vec![OpenProjector, ShowOnTv(JwLibrary), Step::UnspotlightAll, Step::WebcamScene],
        // Closing the projector leaves visible whatever is below it, maybe the second Zoom window.
        Action::EndZoom => {
            vec![ShowOnTv(JwLibrary), Step::UnspotlightAll, Step::WebcamScene, Step::CloseProjector, Step::RaiseJwMedia]
        }
        Action::PrepareAssignment
        | Action::CancelAssignment
        | Action::Retry
        | Action::ConfirmManual
        | Action::ConfirmNormal => vec![],
    }
}

/// What a button puts on the TVs and cannot do without. The ones that go back to JW Library are the way
/// out, so they only warn.
pub fn needed_on_tv(action: Action) -> Option<TvSource> {
    match action {
        Action::PutSpeaker | Action::HideImage => Some(TvSource::Speaker),
        Action::ShowImage => Some(TvSource::JwLibrary),
        Action::StartAssignment => Some(TvSource::Assignment),
        Action::EndSpeech
        | Action::EndAssignment
        | Action::Restore
        | Action::EndZoom
        | Action::PrepareAssignment
        | Action::CancelAssignment
        | Action::Retry
        | Action::ConfirmManual
        | Action::ConfirmNormal => None,
    }
}

/// Whose spotlights are removed.
#[derive(Clone, Copy, PartialEq)]
enum Whose {
    Own,
    Assignees,
    Both,
}

const BY_HAND: &str = "La app todavía no controla Zoom. Ese paso se hace a mano.";

/// Everything a step needs, frozen when the button is pressed.
#[derive(Clone)]
pub struct Context {
    pub platform: Platform,
    pub config: Config,
    pub assignees: Vec<Candidate>,
    /// Who was not in the meeting when checking that nobody was spotlighted.
    gone: Arc<Mutex<Vec<String>>>,
}

/// Projectors of OBS at one moment.
#[derive(Debug, Default)]
pub struct Projectors {
    /// The ones that fill the screen of the TVs.
    pub on_tv: Vec<WindowRef>,
    /// Where the others are, in words.
    pub elsewhere: Vec<String>,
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
            Step::OpenProjector => "Abrir el proyector de OBS en las teles".into(),
            Step::ShowOnTv(TvSource::JwLibrary) => "Mostrar JW Library en las teles".into(),
            Step::ShowOnTv(TvSource::Speaker) => "Mostrar al discursante en las teles".into(),
            Step::ShowOnTv(TvSource::Assignment) => "Mostrar la asignación en las teles".into(),
            Step::ImageScene => "Cambiar OBS a la escena con la imagen".into(),
            Step::WebcamScene => "Regresar OBS a la escena de la cámara".into(),
            Step::SpotlightOwn => "Destacar nuestra cámara en Zoom".into(),
            Step::UnspotlightOwn => "Quitar el destacado de nuestra cámara en Zoom".into(),
            Step::SpotlightAssignee(index) => {
                let name = context.assignees.get(index).map_or("", |person| person.name.as_str());
                format!("Destacar en Zoom a {name}")
            }
            Step::UnspotlightAssignees | Step::UnspotlightAll => "Quitar los destacados en Zoom".into(),
            Step::CloseProjector => "Cerrar el proyector de OBS".into(),
            Step::RaiseJwMedia => "Dejar encima la ventana de JW Library en las teles".into(),
        }
    }

    /// What to do in Zoom when the app does not control it, or `None` if this step is not about Zoom.
    pub fn zoom_task(self) -> Option<&'static str> {
        match self {
            Step::SpotlightOwn => Some("Falta en Zoom: destaca nuestra cámara."),
            Step::UnspotlightOwn => Some("Falta en Zoom: quita el destacado de nuestra cámara."),
            Step::SpotlightAssignee(_) => Some("Falta en Zoom: destaca a quienes participan."),
            Step::UnspotlightAssignees | Step::UnspotlightAll => {
                Some("Falta en Zoom: si alguien sigue destacado, quítale el destacado.")
            }
            Step::OpenProjector
            | Step::ShowOnTv(_)
            | Step::ImageScene
            | Step::WebcamScene
            | Step::CloseProjector
            | Step::RaiseJwMedia => None,
        }
    }

    /// Runs the step and checks its effect. The error is a message for the volunteer.
    pub async fn run(self, context: &Context) -> std::result::Result<(), String> {
        // Zoom may ignore a spotlight added right after another one. Not part of the step's time.
        if matches!(self, Step::SpotlightAssignee(index) if index > 0) {
            sleep(Duration::from_millis(context.config.timing.spotlight_pause_ms.into())).await;
        }
        let limits = Limits::new(&context.config.timing, self.zoom_task().is_some());
        act_and_verify(limits, self.act(context), || self.verify(context)).await
    }

    async fn act(self, context: &Context) -> Result<()> {
        match self {
            Step::OpenProjector => context.open_projector().await,
            Step::ShowOnTv(source) => context.show_on_tv(source).await,
            Step::ImageScene => context.set_scene(&context.config.obs.image_scene, "escena con la imagen en OBS").await,
            Step::WebcamScene => {
                context.set_scene(&context.config.obs.webcam_scene, "escena de la cámara en OBS").await
            }
            Step::SpotlightOwn => {
                let own = usable(context.own().await?)?;
                context.zoom()?.spotlight(&context.config, &own.id).await
            }
            Step::UnspotlightOwn => context.unspotlight(Whose::Own).await,
            Step::SpotlightAssignee(index) => {
                let (person, zoom, config) = (context.assignee(index)?, context.zoom()?, &context.config);
                if index == 0 {
                    zoom.spotlight(config, &person.id).await
                } else {
                    zoom.add_spotlight(config, &person.id).await
                }
            }
            Step::UnspotlightAssignees => context.unspotlight(Whose::Assignees).await,
            Step::UnspotlightAll => {
                if !context.zoom()?.in_meeting(&context.config).await? {
                    return Ok(());
                }
                context.unspotlight(Whose::Both).await
            }
            Step::CloseProjector => context.close_projector().await,
            Step::RaiseJwMedia => context.raise_on_tv(WindowRole::JwMedia).await,
        }
    }

    /// Whether the effect of the step can be seen now.
    pub async fn verify(self, context: &Context) -> Result<bool> {
        match self {
            Step::OpenProjector => Ok(context.projectors().await?.1.on_tv.len() == 1),
            Step::ShowOnTv(source) => context.shown_on_tv(source).await,
            Step::ImageScene => Ok(context.platform.obs.current_scene().await? == context.config.obs.image_scene),
            Step::WebcamScene => Ok(context.platform.obs.current_scene().await? == context.config.obs.webcam_scene),
            Step::SpotlightOwn => {
                let own = context.own().await?;
                context.zoom()?.spotlighted(&context.config, &own.id).await
            }
            Step::UnspotlightOwn => context.none_spotlighted(Whose::Own).await,
            Step::SpotlightAssignee(index) => {
                // The first one must still be there after adding the second, but the second is the one that
                // may take long to be seen. Each question opens a menu, so the first waits for its turn.
                for wanted in context.assignees[..=index].iter().rev() {
                    if !context.zoom()?.spotlighted(&context.config, &wanted.id).await? {
                        return Ok(false);
                    }
                }
                Ok(true)
            }
            Step::UnspotlightAssignees => context.none_spotlighted(Whose::Assignees).await,
            Step::UnspotlightAll => {
                if !context.zoom()?.in_meeting(&context.config).await? {
                    return Ok(true);
                }
                context.none_spotlighted(Whose::Both).await
            }
            Step::CloseProjector => Ok(context.projectors().await?.1.on_tv.is_empty()),
            Step::RaiseJwMedia => context.on_top_of_tv(WindowRole::JwMedia).await,
        }
    }
}

/// How long an action may take, and how long to wait for its effect.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    act: Duration,
    /// For each look at the effect. It may have to go through the list of Zoom again.
    look: Duration,
    /// Until when it looks again if the effect is not seen.
    verify: Duration,
    /// How many times it looks at least, even if that time is up.
    looks: u32,
    in_zoom: bool,
}

impl Limits {
    /// `in_zoom` is whether it may have to look for somebody in the list of Zoom.
    pub fn new(timing: &TimingConfig, in_zoom: bool) -> Self {
        let verify = Duration::from_secs(timing.verify_seconds.into());
        if in_zoom {
            let act = timing.step() + timing.search();
            Self { act, look: act, verify, looks: ZOOM_LOOKS, in_zoom }
        } else {
            Self { act: timing.step(), look: verify, verify, looks: 1, in_zoom }
        }
    }
}

/// Does something within its time and then waits to see its effect. The error is a message for the
/// volunteer. When the time is up the action is dropped, so nothing it had left is done later.
pub async fn act_and_verify<V: Future<Output = Result<bool>>>(
    limits: Limits,
    act: impl Future<Output = Result<()>>,
    verify: impl Fn() -> V,
) -> std::result::Result<(), String> {
    match timeout(limits.act, act).await {
        Err(_) => {
            let slow = if limits.in_zoom { " Zoom o la computadora van muy lentos." } else { "" };
            return Err(format!("No hubo respuesta después de {} segundos.{slow}", limits.act.as_secs()));
        }
        Ok(Err(error)) => return Err(error.to_string()),
        Ok(Ok(())) => {}
    }

    let start = Instant::now();
    let mut looks = 0;
    loop {
        let reason = match timeout(limits.look, verify()).await {
            Ok(Ok(true)) => return Ok(()),
            Ok(Ok(false)) => "Se intentó, pero el cambio no se ve.".to_string(),
            Ok(Err(error)) => format!("No se pudo comprobar el resultado. {error}"),
            Err(_) => "No se pudo comprobar el resultado: no hubo respuesta.".to_string(),
        };
        looks += 1;
        // The looks that are missing are not worth more than what a single one may take.
        let waited = start.elapsed();
        if waited >= limits.verify && (looks >= limits.looks || waited >= limits.look) {
            return Err(reason);
        }
        sleep(VERIFY_INTERVAL).await;
    }
}

impl Context {
    pub fn new(platform: Platform, config: Config, assignees: Vec<Candidate>) -> Self {
        Self { platform, config, assignees, gone: Arc::default() }
    }

    fn gone(&self) -> std::sync::MutexGuard<'_, Vec<String>> {
        self.gone.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What to look at in Zoom because somebody was not there to remove their spotlight. Only once.
    pub fn take_gone_task(&self) -> Option<String> {
        let gone = std::mem::take(&mut *self.gone());
        match gone.as_slice() {
            [] => None,
            [name] => Some(format!("{name} ya no aparece en Zoom con ese nombre. Revisa que no siga destacado.")),
            names => Some(format!(
                "{} ya no aparecen en Zoom con esos nombres. Revisa que no sigan destacados.",
                names.join(" y ")
            )),
        }
    }

    fn zoom(&self) -> Result<&Arc<dyn ZoomController>> {
        zoom_of(&self.platform)
    }

    pub fn guard(&self) -> Result<TimerGuard> {
        TimerGuard::new(&self.config, self.platform.trial)
    }

    pub async fn tv(&self) -> Result<Display> {
        let tv = self.config.displays.find_tv(&self.platform.displays.list().await?)?;
        if tv.id == self.config.displays.monitors.timer {
            return Err(other("La pantalla de las teles está configurada igual que la del timer."));
        }
        Ok(tv)
    }

    pub async fn window(&self, role: WindowRole) -> Result<WindowRef> {
        if role == WindowRole::JwMedia {
            let media = media_window(&self.platform, &self.config).await?;
            return media.map(|media| media.window).ok_or_else(|| other(JW_MEDIA_MISSING));
        }
        let pattern = self.config.windows.pattern(role);
        if pattern.is_empty() {
            return Err(not_configured(role.label()));
        }
        self.platform.windows.find(&pattern).await?.ok_or_else(|| PlatformError::WindowNotFound(role.label().into()))
    }

    async fn raise_on_tv(&self, role: WindowRole) -> Result<()> {
        let display = self.tv().await?;
        let window = self.window(role).await?;
        // Windows stay fixed on the TVs. Raising one that is elsewhere could cover another screen.
        if self.platform.windows.placement(&window).await?.display != display.index {
            return Err(other(format!(
                "La ventana «{}» ({}) no está en la pantalla de las teles. Muévela ahí primero.",
                window.title,
                role.label()
            )));
        }
        self.platform.windows.raise(&window, &self.guard()?).await
    }

    pub async fn on_top_of_tv(&self, role: WindowRole) -> Result<bool> {
        let window = self.window(role).await?;
        let top = self.platform.windows.topmost_on(&self.tv().await?).await?;
        Ok(top.is_some_and(|top| top.id == window.id))
    }

    /// The projectors of OBS, and the screen of the TVs they were compared with.
    pub async fn projectors(&self) -> Result<(Display, Projectors)> {
        let windows = &self.config.windows;
        if !windows.knows_the_projector() {
            return Err(not_configured("cómo reconocer el proyector de OBS (programa y título)"));
        }
        let tv = self.tv().await?;
        let mut found = Projectors::default();
        for window in self.platform.windows.find_all(&windows.obs_projector).await? {
            match self.platform.windows.placement(&window).await {
                Ok(placement) if placement.fills(tv.area()) => found.on_tv.push(window),
                Ok(placement) if placement.display == tv.index => {
                    found.elsewhere.push("las teles, pero sin llenar la pantalla".into());
                }
                Ok(placement) => found.elsewhere.push(format!("la pantalla {}", placement.display)),
                Err(PlatformError::WindowMinimized(_)) => found.elsewhere.push("una ventana minimizada".into()),
                // Closed while reading.
                Err(PlatformError::WindowNotFound(_)) => {}
                Err(error) => return Err(error),
            }
        }
        Ok((tv, found))
    }

    /// Opens it only when there is no doubt that it is missing.
    async fn open_projector(&self) -> Result<()> {
        let (tv, found) = self.projectors().await?;
        match found.on_tv.len() {
            1 => return Ok(()),
            0 if found.elsewhere.is_empty() => {}
            0 => {
                return Err(other(format!(
                    "Hay un proyector de OBS en {}, y ninguno en las teles. La app no abre otro: ciérralo (Esc sobre él) y vuelve a intentarlo.",
                    found.elsewhere.join(" y ")
                )));
            }
            count => {
                return Err(other(format!(
                    "Hay {count} proyectores de OBS en las teles. Deja solo uno: cierra los demás con Esc."
                )));
            }
        }
        let scene = self.config.obs.projector_scene.trim();
        if scene.is_empty() {
            return Err(not_configured("escena del proyector en OBS"));
        }
        // It puts a window over a whole screen, so the app must know where the timer is.
        self.guard()?;
        let monitor = self.obs_monitor(&tv).await?;
        self.platform.obs.open_projector(scene, monitor).await
    }

    /// The screen of the TVs as OBS numbers it, found by where it is: OBS has its own numbers.
    pub async fn obs_monitor(&self, tv: &Display) -> Result<u32> {
        let monitors = self.platform.obs.monitors().await?;
        let mut found = monitors.iter().filter(|monitor| (monitor.x, monitor.y) == (tv.x, tv.y));
        match (found.next(), found.next()) {
            (Some(monitor), None) => Ok(monitor.index),
            (None, _) => Err(other(
                "OBS no ve ninguna pantalla en el lugar de las teles. Revisa el cable, o cierra OBS y ábrelo otra vez.",
            )),
            (Some(_), Some(_)) => {
                Err(other("OBS ve dos pantallas en el lugar de las teles. Avisa a quien mantiene la app."))
            }
        }
    }

    /// Closes the one on the TVs, only if it is the only one there.
    async fn close_projector(&self) -> Result<()> {
        let (tv, found) = self.projectors().await?;
        match found.on_tv.as_slice() {
            [] => Ok(()),
            [window] => {
                let pattern = &self.config.windows.obs_projector;
                self.platform.windows.close_projector(window, pattern, &tv, &self.guard()?).await
            }
            several => Err(other(format!(
                "Hay {} proyectores de OBS en las teles, y la app no sabe cuál cerrar. Ciérralos con Esc.",
                several.len()
            ))),
        }
    }

    fn projector_sources(&self, source: TvSource) -> Result<(&str, &str, Vec<&str>)> {
        let scene = self.config.obs.projector_scene.trim();
        if scene.is_empty() {
            return Err(not_configured("escena del proyector en OBS"));
        }
        let sources = &self.config.obs.sources;
        let wanted = sources.get(source);
        if wanted.is_empty() {
            return Err(not_configured(source.label()));
        }
        // Speaker and assignment may be the same source. One not chosen yet is not there to hide.
        let mut others: Vec<&str> = TvSource::ALL
            .iter()
            .map(|other| sources.get(*other))
            .filter(|name| !name.is_empty() && *name != wanted)
            .collect();
        others.dedup();
        Ok((scene, wanted, others))
    }

    /// The wanted source goes up first, so the TVs never go blank. Only what is different changes.
    async fn show_on_tv(&self, source: TvSource) -> Result<()> {
        let (scene, wanted, others) = self.projector_sources(source)?;
        let obs = &self.platform.obs;
        if !obs.source_shown(scene, wanted).await? {
            obs.show_source(scene, wanted, true).await?;
        }
        for other in others {
            if obs.source_shown(scene, other).await? {
                obs.show_source(scene, other, false).await?;
            }
        }
        Ok(())
    }

    async fn shown_on_tv(&self, source: TvSource) -> Result<bool> {
        let (scene, wanted, others) = self.projector_sources(source)?;
        let obs = &self.platform.obs;
        if !obs.source_shown(scene, wanted).await? {
            return Ok(false);
        }
        for other in others {
            if obs.source_shown(scene, other).await? {
                return Ok(false);
            }
        }
        Ok(true)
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

    async fn own(&self) -> Result<Participant> {
        own_participant(&self.platform, &self.config).await
    }

    /// Who this is about, one by one: the list of Zoom may have to move from one to the other.
    async fn people(&self, whose: Whose) -> Result<Vec<Candidate>> {
        let mut people = vec![];
        if whose != Whose::Assignees {
            people.push(Candidate::from(&self.own().await?));
        }
        if whose != Whose::Own {
            people.extend(self.assignees.iter().cloned());
        }
        Ok(people)
    }

    /// Removes the spotlights without asking first who has one: their menu would open twice. With nothing
    /// to remove, Zoom does nothing.
    async fn unspotlight(&self, whose: Whose) -> Result<()> {
        for person in self.people(whose).await? {
            if_there(&person, self.zoom()?.remove_spotlight(&self.config, &person.id).await)?;
        }
        Ok(())
    }

    /// The list does not say who is spotlighted, so their menus are asked.
    async fn none_spotlighted(&self, whose: Whose) -> Result<bool> {
        let mut gone = vec![];
        for person in self.people(whose).await? {
            match if_there(&person, self.zoom()?.spotlighted(&self.config, &person.id).await)? {
                Some(true) => return Ok(false),
                Some(false) => {}
                None => gone.push(person.name),
            }
        }
        *self.gone() = gone;
        Ok(true)
    }
}

/// `None` if that person is not in the meeting with that name. Only the whole list says that: if it could
/// not be seen, it is an error.
fn if_there<T>(person: &Candidate, answer: Result<T>) -> Result<Option<T>> {
    match answer {
        Err(PlatformError::ParticipantNotFound(_)) => Ok(None),
        Err(PlatformError::ParticipantOutOfSight(_)) => Err(PlatformError::ParticipantOutOfSight(person.name.clone())),
        answer => answer.map(Some),
    }
}

fn zoom_of(platform: &Platform) -> Result<&Arc<dyn ZoomController>> {
    platform.zoom.as_ref().ok_or_else(|| other(BY_HAND))
}

/// This laptop in the participants list: the row that Zoom marks "yo".
pub async fn own_participant(platform: &Platform, config: &Config) -> Result<Participant> {
    let list = zoom_of(platform)?.search(config, &Wanted::Me).await?;
    let complete = list.complete();
    let mut found = list.people.into_iter().filter(|person| person.me);
    match (found.next(), found.next()) {
        (Some(own), None) => Ok(own),
        (Some(_), Some(_)) => Err(other("Zoom marca más de un participante como esta laptop.")),
        (None, _) if !complete => Err(PlatformError::ParticipantOutOfSight("Esta laptop".into())),
        (None, _) => Err(other(format!(
            "No se encontró a esta laptop en el panel de participantes de Zoom (la fila marcada «{}»).",
            config.zoom.me_marker.trim()
        ))),
    }
}

/// Reads must not hang the app either.
pub async fn within<T>(limit: Duration, read: impl Future<Output = Result<T>>) -> Result<T> {
    let late = |_| Err(PlatformError::NoAnswer(format!("No hubo respuesta en {} segundos.", limit.as_secs())));
    timeout(limit, read).await.unwrap_or_else(late)
}
