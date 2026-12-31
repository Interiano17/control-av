//! Owns the state. Runs one sequence at a time and tells the interface about every change.

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;
use tokio::time::Instant;

use super::sequences::{needed_on_tv, steps, within, Context, Projectors, Step};
use super::state::{Action, AppState, Mode};
use super::{jw_windows, tv_windows, zoom_windows};
use crate::assignments::{clean_names, this_week, AssignmentsFile, Changed};
use crate::backup::{self, Backup};
use crate::checks::{self, CheckStage, Health, Progress, SystemCheck};
use crate::config::{Config, ConfigFile, TvSource, WindowRole};
use crate::log_file::{Kind, LogFile};
use crate::names::{doubt_absences, resolve, Candidate, Slot};
use crate::platform::{
    AppliedShortcuts, Display, Participant, ParticipantList, Platform, ShortcutKey, Sources, WindowInfo, ZoomUse,
};
use crate::session::{Session, SessionFile};
use crate::storage::Loaded;

mod automatic;
mod checking;
mod known_people;
mod preparing;
mod record;
mod report;
mod updates;
mod watching;
pub mod window_test;
pub mod zoom_test;

use automatic::{caught, Routine};
use known_people::{KnownPeople, NotedZoom};
use preparing::{slots_for, Roster};
use record::Measures;
use report::LastCheck;
use updates::{PendingUpdate, UpdateOffer, UpdateStage};
use watching::TvProblem;

/// Lines on screen.
const LOG_LIMIT: usize = 100;
/// Lines for the report.
const LOG_KEPT: usize = 2000;
const READ_LIMIT: Duration = Duration::from_secs(5);
/// Between two looks at everything else while the list of Zoom is being read, which may take long.
const LOOK_INTERVAL: Duration = Duration::from_secs(2);
/// Failed readings of Zoom in a row that do not let an assignment start. One may be a bad moment.
const BLIND: u32 = 2;
const UNEXPECTED: &str = "Ocurrió un error inesperado en la app.";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LogLevel {
    Info,
    Ok,
    Error,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct LogEntry {
    pub id: u32,
    pub time: String,
    pub text: String,
    pub level: LogLevel,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct RunningStep {
    pub label: String,
    pub number: u32,
    pub total: u32,
}

/// Everything the interface needs to draw itself.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub state: AppState,
    pub running: Option<RunningStep>,
    /// Buttons that can be pressed now.
    pub allowed: Vec<Action>,
    /// The keys that press some of them, only the ones that work.
    pub shortcuts: Vec<ShortcutKey>,
    /// Whether "Revisar sistema" and "Leer participantes" can be used now.
    pub can_check: bool,
    pub slots: Vec<Slot>,
    pub saved_assignments: Vec<Vec<String>>,
    pub health: Health,
    /// Newest first.
    pub log: Vec<LogEntry>,
    pub warning: Option<String>,
    /// What the app does by itself failed because of a bug. Gone when it works again.
    pub automatic_problem: Option<String>,
    /// Why the second Zoom window does not have its title. Gone as soon as it is solved.
    pub zoom_title_problem: Option<String>,
    /// The same for the window of JW Library for the TVs.
    pub jw_title_problem: Option<String>,
    /// Why the TVs may not show what they should. Gone as soon as it is solved.
    pub tv_problem: Option<TvProblem>,
    /// Why nobody knows how the people of the assignment are now. `slots` has the last known.
    pub people_problem: Option<String>,
    /// Why the file of what is going on could not be saved or deleted. It blocks nothing.
    pub session_problem: Option<String>,
    pub update: Option<UpdateOffer>,
    /// What is left to do or to look at in Zoom, because the app does not control it or did not find
    /// somebody. It blocks nothing.
    pub zoom_task: Option<String>,
    /// The app was asked to close with the projector open: "¿Cerrar el proyector…?".
    pub close_question: bool,
    /// The app will close when the running action ends.
    pub closing: bool,
    pub sources: Sources,
    /// This is the trial app, which has some options of its own.
    pub trial: bool,
}

/// What a button still has to do.
#[derive(Clone)]
struct Plan {
    /// The button, also when it is tried again.
    action: Action,
    steps: Vec<Step>,
    /// What the volunteer does in Zoom. It goes last, once the TVs and OBS are in place.
    by_hand: Vec<Step>,
}

impl Plan {
    /// The window that it cannot do without, if it is still going to show it.
    fn needs(&self) -> Option<TvSource> {
        needed_on_tv(self.action).filter(|source| self.steps.contains(&Step::ShowOnTv(*source)))
    }
}

struct Inner {
    state: AppState,
    /// From the step that failed on, to try it again. Only with `AppState::Error`.
    unfinished: Option<Plan>,
    running: Option<RunningStep>,
    names: Vec<String>,
    chosen: Vec<Option<Candidate>>,
    slots: Vec<Slot>,
    /// Who was in the meeting the last time it was read, while preparing.
    people: ParticipantList,
    /// Goes up with each "Preparar".
    preparation: u64,
    /// People in the assignment that was started, until everything is back to normal.
    live: Vec<Candidate>,
    /// What is going on, to remember it if the app closes. While something is being ended it is still that.
    during: Mode,
    /// The app closed and could not read who it had spotlighted.
    names_lost: bool,
    saved_assignments: Vec<Vec<String>>,
    health: Health,
    /// What the app does by itself and ended in a bug the last time.
    broken: Vec<Routine>,
    last_check: Option<LastCheck>,
    log: VecDeque<LogEntry>,
    next_log_id: u32,
    /// The line of each window that was renamed, and how many times it was.
    renames: HashMap<WindowRole, (u32, u32)>,
    log_file: LogFile,
    measures: Measures,
    config: Config,
    /// Keys that work now.
    shortcuts: Vec<ShortcutKey>,
    warnings: Warnings,
    log_file_told: bool,
    zoom_title_problem: Option<String>,
    jw_title_problem: Option<String>,
    tv_problem: Option<TvProblem>,
    /// Since when something is wrong on the TVs, before warning about it.
    tv_doubt: Option<Instant>,
    people_problem: Option<String>,
    /// Readings of Zoom in a row that failed while preparing.
    people_failures: u32,
    /// When to look again at the people of the assignment. `None` is now.
    people_due: Option<Instant>,
    /// Goes up with each button, so what was read before it is not used after it.
    presses: u64,
    session_problem: Option<String>,
    update: Option<PendingUpdate>,
    zoom_by_hand: bool,
    zoom_task: Option<String>,
    close_question: bool,
    /// The app was asked to close, and it is waiting for the running action or looking at the projector.
    closing: bool,
    /// The volunteer already decided to close. Closing the app must not ask again.
    leaving: bool,
}

/// Why something the app keeps, or the shortcuts, may not be as expected. Each one goes away by itself.
#[derive(Default)]
struct Warnings {
    settings: Option<String>,
    names: Option<String>,
    shortcuts: Vec<String>,
    log_file: Option<String>,
}

impl Warnings {
    fn text(&self) -> Option<String> {
        let all: Vec<&str> = [&self.settings, &self.names, &self.log_file]
            .into_iter()
            .flatten()
            .chain(&self.shortcuts)
            .map(String::as_str)
            .collect();
        (!all.is_empty()).then(|| all.join(" "))
    }
}

/// What to do when somebody closes the window of the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    Now,
    /// The interface asks first, because the projector is open.
    Ask,
    /// There is something to read first, or it is already closing.
    Stay,
}

/// The answer to "¿Cerrar el proyector y dejar JW Library en las teles?".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CloseAnswer {
    /// "Terminar con Zoom" and then close the app.
    EndZoom,
    /// Close the app and leave the projector as it is.
    LeaveOpen,
    /// Do not close the app.
    Cancel,
}

pub struct Engine {
    platform: Platform,
    config_file: ConfigFile,
    assignments: AssignmentsFile,
    session_file: SessionFile,
    log_file: LogFile,
    people: Arc<Mutex<KnownPeople>>,
    tested: window_test::Moved,
    /// Held while a window gets its title.
    naming: tokio::sync::Mutex<()>,
    /// Who is in the meeting, while an assignment is prepared in a big one. Held while reading it.
    roster: tokio::sync::Mutex<Option<Roster>>,
    /// A button was pressed, so whatever was only looking stops.
    interrupt: tokio::sync::Notify,
    /// Held by "Revisar sistema" and "Leer participantes" while they look, so there is one at a time.
    checking: tokio::sync::Mutex<()>,
    /// What the interface shows changed.
    changed: tokio::sync::Notify,
    /// Held while looking at the TVs.
    watching: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
    emitting: Mutex<()>,
    notify: Box<dyn Fn(Snapshot) + Send + Sync>,
}

impl Inner {
    /// Something is running, or the app is about to close.
    fn occupied(&self) -> bool {
        self.running.is_some() || self.closing || self.leaving
    }

    /// What was running ended. If it failed, the app does not close, to show what was left.
    fn end_running(&mut self, went_well: bool) {
        self.running = None;
        if !went_well {
            self.closing = false;
        }
    }

    /// Nothing can start now, also when the app is about to close to update itself.
    fn busy(&self) -> bool {
        self.occupied() || self.update.as_ref().is_some_and(|update| update.stage == UpdateStage::Installing)
    }

    fn can(&self, action: Action) -> bool {
        !self.busy()
            && self.state.next(action).is_some()
            && (action != Action::StartAssignment || (self.assignees().is_some() && self.people_failures < BLIND))
            // An assignment depends on reading the cameras, so it cannot be done halfway.
            && (action != Action::PrepareAssignment || !self.zoom_by_hand)
            && (action != Action::Retry || self.unfinished.is_some())
    }

    /// Everybody in the assignment, only when all the cameras are on.
    fn assignees(&self) -> Option<Vec<Candidate>> {
        if self.slots.is_empty() {
            return None;
        }
        self.slots.iter().map(|slot| slot.ready().cloned()).collect()
    }

    fn add_log(&mut self, level: LogLevel, text: impl Into<String>) {
        let text = text.into();
        self.write(level, &text);
        self.show(level, text);
    }

    /// Only in the file of the day.
    fn write(&self, level: LogLevel, text: &str) {
        let kind = match level {
            LogLevel::Info => Kind::Note,
            LogLevel::Ok => Kind::Ok,
            LogLevel::Error => Kind::Error,
        };
        self.log_file.write(kind, text);
    }

    /// Only on screen.
    fn show(&mut self, level: LogLevel, text: String) {
        self.next_log_id += 1;
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        self.log.push_front(LogEntry { id: self.next_log_id, time, text, level });
        self.log.truncate(LOG_KEPT);
    }

    /// Zoom may take the title away again and again. On screen it is one line for each window, so it does
    /// not push out everything else.
    fn add_rename(&mut self, role: WindowRole, text: String) {
        self.write(LogLevel::Ok, &text);
        let (last, times) = self.renames.get(&role).copied().unwrap_or_default();
        self.log.retain(|entry| entry.id != last);
        let times = times + 1;
        self.show(LogLevel::Ok, if times == 1 { text } else { format!("{text} ({times} veces)") });
        self.renames.insert(role, (self.next_log_id, times));
    }

    /// A problem with the file of what is going on never stops a button. It is noted once while it lasts.
    fn note_session(&mut self, result: Result<(), String>) {
        let problem = result.err();
        if let Some(problem) = problem.as_ref().filter(|problem| self.session_problem.as_ref() != Some(problem)) {
            self.add_log(LogLevel::Error, problem);
        }
        self.session_problem = problem;
    }
}

impl Engine {
    pub fn new(
        platform: Platform,
        dir: &Path,
        defaults: Config,
        notify: impl Fn(Snapshot) + Send + Sync + 'static,
    ) -> Self {
        let config_file = ConfigFile::new(dir, defaults);
        let assignments = AssignmentsFile::new(dir);
        let log_file = record::open_log(dir, &platform);
        let (config, settings) = config_file.load();
        let (saved_assignments, names) = assignments.load(&this_week());
        // They are not in "Lo que ha hecho la app", because the interface already shows them.
        for warning in [&settings, &names].into_iter().flatten() {
            log_file.write(Kind::Error, warning);
        }
        let session_file = SessionFile::new(dir);
        let (state, during, live) = match session_file.load() {
            Loaded::Missing => (AppState::Idle, Mode::Idle, vec![]),
            Loaded::Ok(session) => {
                let (during, people) = (session.during, session.people.clone());
                (AppState::Interrupted { session: Some(session) }, during, people)
            }
            Loaded::Damaged => (AppState::Interrupted { session: None }, Mode::Idle, vec![]),
        };
        let people = Arc::<Mutex<KnownPeople>>::default();
        {
            let mut known = known_people::lock(&people);
            live.iter().for_each(|person| known.see(person));
            saved_assignments.iter().for_each(|names| known.typed(names));
        }
        let noted = |zoom| Arc::new(NotedZoom { zoom, people: people.clone() }) as _;
        let platform = Platform { zoom: platform.zoom.clone().map(noted), ..platform };
        // Zoom may be read and still be done by hand, as in the trial app before it can spotlight.
        let zoom_by_hand = platform.zoom_use() != ZoomUse::Controls;
        let engine = Self {
            platform,
            config_file,
            assignments,
            session_file,
            log_file: log_file.clone(),
            people,
            tested: Arc::default(),
            naming: tokio::sync::Mutex::default(),
            roster: tokio::sync::Mutex::default(),
            interrupt: tokio::sync::Notify::new(),
            checking: tokio::sync::Mutex::default(),
            changed: tokio::sync::Notify::new(),
            watching: tokio::sync::Mutex::default(),
            inner: Mutex::new(Inner {
                names_lost: state == AppState::Interrupted { session: None },
                state,
                unfinished: None,
                running: None,
                names: vec![],
                chosen: vec![],
                slots: vec![],
                people: ParticipantList::default(),
                preparation: 0,
                live,
                during,
                saved_assignments,
                health: Health::default(),
                broken: vec![],
                last_check: None,
                log: VecDeque::new(),
                next_log_id: 0,
                renames: HashMap::new(),
                log_file,
                measures: Measures::default(),
                config,
                shortcuts: vec![],
                warnings: Warnings { settings, names, ..Default::default() },
                log_file_told: false,
                zoom_title_problem: None,
                jw_title_problem: None,
                tv_problem: None,
                tv_doubt: None,
                people_problem: None,
                people_failures: 0,
                people_due: None,
                presses: 0,
                session_problem: None,
                update: None,
                zoom_by_hand,
                zoom_task: None,
                close_question: false,
                closing: false,
                leaving: false,
            }),
            emitting: Mutex::new(()),
            notify: Box::new(notify),
        };
        {
            let mut inner = engine.inner();
            if matches!(inner.state, AppState::Interrupted { .. }) {
                inner.add_log(LogLevel::Error, "La app se cerró sin terminar lo que estaba en curso");
            }
        }
        engine
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn config(&self) -> Config {
        self.inner().config.clone()
    }

    pub fn snapshot(&self) -> Snapshot {
        let inner = self.inner();
        Snapshot {
            state: inner.state.clone(),
            running: inner.running.clone(),
            allowed: Action::ALL.into_iter().filter(|action| inner.can(*action)).collect(),
            shortcuts: inner.shortcuts.clone(),
            can_check: !inner.busy(),
            slots: inner.slots.clone(),
            saved_assignments: inner.saved_assignments.clone(),
            health: inner.health.clone(),
            log: inner.log.iter().take(LOG_LIMIT).cloned().collect(),
            warning: inner.warnings.text(),
            automatic_problem: inner.automatic_problem(),
            zoom_title_problem: inner.zoom_title_problem.clone(),
            jw_title_problem: inner.jw_title_problem.clone(),
            tv_problem: inner.tv_problem.clone(),
            people_problem: inner.people_problem.clone(),
            session_problem: inner.session_problem.clone(),
            update: inner.update_offer(),
            zoom_task: inner.zoom_task.clone(),
            close_question: inner.close_question,
            closing: inner.closing && inner.running.is_some(),
            sources: self.platform.sources,
            trial: self.platform.trial,
        }
    }

    /// Taking and sending the snapshot under one lock keeps an older one from arriving last.
    fn emit(&self) {
        let _order = self.emitting.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (self.notify)(self.snapshot());
        self.changed.notify_waiters();
    }

    /// Runs a button. `Err` means it did not start, because it does not apply or its window is missing. A
    /// failed step ends in `AppState::Error`.
    pub async fn run(&self, action: Action) -> Result<(), String> {
        if action == Action::PrepareAssignment {
            return Err("Escribe primero los nombres.".into());
        }
        self.run_with(action, |_| {}).await
    }

    pub async fn prepare(&self, names: &[String]) -> Result<(), String> {
        let names = clean_names(names)?;
        known_people::lock(&self.people).typed(&names);
        self.run_with(Action::PrepareAssignment, |inner| {
            inner.chosen = vec![None; names.len()];
            inner.slots = names.iter().map(|name| Slot::searching(name)).collect();
            inner.people = ParticipantList::default();
            inner.preparation += 1;
            inner.names = names;
        })
        .await?;
        self.refresh().await;
        Ok(())
    }

    async fn run_with(&self, action: Action, start: impl FnOnce(&mut Inner)) -> Result<(), String> {
        // Checking and reserving happen under the same lock, so a double click runs only once.
        let (target, context, plan, labels) = {
            let mut inner = self.inner();
            let target = match inner.state.next(action) {
                Some(target) if inner.can(action) => target,
                _ => return Err(format!("\"{}\" no se puede usar en este momento.", action.label())),
            };
            let assignees = match action {
                Action::StartAssignment => inner.assignees().unwrap_or_default(),
                _ => inner.live.clone(),
            };
            let context = Context::new(self.platform.clone(), inner.config.clone(), assignees);
            let plan = match &inner.unfinished {
                Some(unfinished) if action == Action::Retry => unfinished.clone(),
                _ => {
                    let (by_hand, steps) = steps(action, context.assignees.len())
                        .into_iter()
                        .partition(|step| inner.zoom_by_hand && step.zoom_task().is_some());
                    Plan { action, steps, by_hand }
                }
            };
            let labels: Vec<String> = plan.steps.iter().map(|step| step.label(&context)).collect();
            let first = labels.first().cloned().unwrap_or_default();
            inner.running = Some(RunningStep { label: first, number: 1, total: labels.len() as u32 });
            inner.presses += 1;
            (target, context, plan, labels)
        };
        let start_time = Instant::now();
        let what = format!("Acción «{}»", action.label());
        self.stop_looking().await;

        // Before anything changes, so the volunteer opens the window and presses again.
        if let Some(source) = plan.needs() {
            if let Err(problem) = self.ready_window(&context, source).await {
                self.note_time(&what, start_time, false);
                return Err(self.reject(action, &problem));
            }
        }

        {
            let mut inner = self.inner();
            start(&mut inner);
            inner.unfinished = None;
            inner.live = context.assignees.clone();
            if !target.is_normal() {
                inner.during = target;
            }
            if !plan.by_hand.is_empty() {
                inner.zoom_task = None;
            }
            inner.tv_problem = None;
            inner.tv_doubt = None;
            inner.people_problem = None;
            inner.people_failures = 0;
            inner.people_due = None;
            inner.add_log(LogLevel::Info, action.label());
            // Before the first step, so it is known even if the app closes halfway. A file that could not
            // be read stays: a new one would say that nobody was spotlighted.
            if !plan.steps.is_empty() && !inner.names_lost {
                let session = Session::now(inner.during, inner.live.clone());
                inner.note_session(self.session_file.save(&session));
            }
        }

        for (index, step) in plan.steps.iter().copied().enumerate() {
            self.inner().running = Some(RunningStep {
                label: labels[index].clone(),
                number: index as u32 + 1,
                total: labels.len() as u32,
            });
            self.emit();
            let step_time = Instant::now();
            let window = match step {
                // It may have closed since the button was pressed. The last step of "Terminar con Zoom"
                // already needs the one of JW Library.
                Step::ShowOnTv(source) if plan.action != Action::EndZoom => self.ready_window(&context, source).await,
                _ => Ok(()),
            };
            let result = match &window {
                Err(problem) if needed_on_tv(plan.action).is_some() => Err(problem.clone()),
                _ => run_guarded(step, &context).await,
            };
            self.note_time(&format!("Paso «{}»", labels[index]), step_time, result.is_ok());
            if let Err(message) = result {
                self.note_time(&what, start_time, false);
                let mut remaining = labels[index..].to_vec();
                remaining.extend(plan.by_hand.iter().map(|step| step.label(&context)));
                let unfinished = Plan { steps: plan.steps[index..].to_vec(), ..plan };
                self.fail(target, remaining, unfinished, message);
                return Ok(());
            }
            let mut inner = self.inner();
            inner.add_log(LogLevel::Ok, &labels[index]);
            // Now, so it is not lost if another step fails.
            if let Some(task) = context.take_gone_task() {
                inner.add_log(LogLevel::Info, &task);
                inner.zoom_task = Some(task);
            }
            if let Err(problem) = window {
                let problem = TvProblem::empty(&problem);
                inner.add_log(LogLevel::Error, &problem.text);
                inner.tv_problem = Some(problem);
            }
        }

        {
            let mut inner = self.inner();
            inner.end_running(true);
            inner.state = target.into();
            if let Some(task) = plan.by_hand.iter().find_map(|step| step.zoom_task()) {
                inner.zoom_task = Some(task.into());
            }
            if target.is_normal() {
                // The step only looked at our camera, so somebody else may still be spotlighted.
                if std::mem::take(&mut inner.names_lost) && action != Action::ConfirmNormal {
                    inner.zoom_task = Step::UnspotlightAll.zoom_task().map(Into::into);
                }
                inner.during = Mode::Idle;
                inner.note_session(self.session_file.clear());
                inner.names.clear();
                inner.chosen.clear();
                inner.slots.clear();
                inner.live.clear();
            }
        }
        self.note_time(&what, start_time, true);
        self.emit();
        Ok(())
    }

    /// The button does not start, and everything stays as it was. Returns what to tell the volunteer.
    fn reject(&self, action: Action, problem: &str) -> String {
        let label = action.label();
        {
            let mut inner = self.inner();
            inner.end_running(false);
            inner.add_log(LogLevel::Error, format!("No empezó: {label}. {problem}"));
        }
        self.emit();
        format!("No se cambió nada. {problem} Después, vuelve a pulsar «{label}».")
    }

    fn fail(&self, target: Mode, remaining: Vec<String>, unfinished: Plan, message: String) {
        let mut inner = self.inner();
        let step = remaining.first().cloned().unwrap_or_default();
        inner.end_running(false);
        inner.add_log(LogLevel::Error, format!("Falló: {step}. {message}"));
        inner.unfinished = Some(unfinished);
        inner.state = AppState::Error { step, message, remaining, target };
        drop(inner);
        self.emit();
    }

    /// "Listo, ya lo hice". The app cannot check it, and the log says so.
    pub fn confirm_zoom_task(&self) {
        {
            let mut inner = self.inner();
            if let Some(task) = inner.zoom_task.take() {
                inner.add_log(LogLevel::Info, format!("Confirmado a mano. {task}"));
            }
        }
        self.emit();
    }

    pub async fn choose(&self, slot: usize, participant_id: String) -> Result<(), String> {
        {
            let mut inner = self.inner();
            let person = inner.people.people.iter().find(|person| person.id == participant_id).map(Candidate::from);
            let Some(person) = person else { return Err("Esa persona ya no está en la reunión.".into()) };
            match inner.chosen.get_mut(slot) {
                Some(chosen) => *chosen = Some(person),
                None => return Err("Esa persona ya no está en la asignación.".into()),
            }
            inner.people_due = None;
            inner.slots = slots_for(&inner.names, &inner.chosen, &inner.people);
            known_people::lock(&self.people).link(&inner.slots);
        }
        self.emit();
        Ok(())
    }

    /// Reads connections and cameras. Called on a timer; the only thing it changes outside the app is
    /// the title of the second Zoom window and of the one of JW Library for the TVs.
    pub async fn refresh(&self) {
        if self.inner().running.is_some() {
            return;
        }
        self.automatic(Routine::Look, async {
            self.look_around().await;
            // In a big meeting it may take long, and the rest cannot wait for it. A look that already started
            // is not cut, so a title that was changed is always noted.
            let done = tokio::sync::Notify::new();
            let people = async {
                self.refresh_people().await;
                done.notify_one();
            };
            tokio::join!(people, self.keep_looking_around(&done));
            self.refresh_update().await;
        })
        .await;
    }

    async fn refresh_people(&self) {
        self.refresh_slots().await;
        self.watch_people().await;
    }

    async fn keep_looking_around(&self, done: &tokio::sync::Notify) {
        while tokio::time::timeout(LOOK_INTERVAL, done.notified()).await.is_err() {
            self.look_around().await;
        }
    }

    /// Everything but the people: the connections, the titles of the windows and the TVs.
    async fn look_around(&self) {
        let config = {
            let inner = self.inner();
            if inner.running.is_some() {
                return;
            }
            inner.config.clone()
        };
        let start = Instant::now();
        let health = checks::health(&self.platform, &config).await;
        let changed = {
            let mut inner = self.inner();
            let changed = inner.health != health;
            match (inner.health.obs.is_ok(), health.obs.is_ok()) {
                (false, true) => inner.add_log(LogLevel::Info, "OBS conectado"),
                (true, false) => inner.add_log(LogLevel::Error, "Se perdió la conexión con OBS"),
                _ => {}
            }
            inner.note_lights(&health);
            inner.health = health;
            changed
        };
        if changed {
            self.emit();
        }
        self.name_windows().await;
        self.watch_tvs().await;
        self.measure_look(start);
        self.note_log_file();
    }

    /// Titles that OBS needs, one window after the other. Never during a sequence, which only calls
    /// `name_zoom_window`.
    async fn name_windows(&self) {
        let Ok(_naming) = self.naming.try_lock() else { return };
        for role in [WindowRole::ZoomSecond, WindowRole::JwMedia] {
            let config = {
                let inner = self.inner();
                if inner.busy() {
                    return;
                }
                inner.config.clone()
            };
            let (title, result) = if role == WindowRole::JwMedia {
                (&config.windows.jw_media_title, jw_windows::name_media_window(&self.platform, &config).await)
            } else {
                (&config.windows.zoom_second_title, zoom_windows::name_second_window(&self.platform, &config).await)
            };
            self.note_title(role, title.trim(), result);
        }
    }

    /// The window that is about to be on the TVs, with the titles that OBS needs to find it.
    async fn ready_window(&self, context: &Context, source: TvSource) -> Result<(), String> {
        let named = self.name_zoom_window(context, source).await;
        check_window(context, source).await?;
        // That check already looked at the title, but only if it is the second window that will be seen.
        if tv_windows::shows_second(&context.config, source) {
            return Ok(());
        }
        named.map_err(|problem| {
            let title = context.config.windows.zoom_second_title.trim();
            format!(
                "No se pudo poner el título «{title}» a la segunda ventana de Zoom, y OBS podría mostrar esa en \
                 lugar de la principal. {problem}"
            )
        })
    }

    /// Zoom takes the title back several times in the seconds after a spotlight changes, and then its two
    /// windows have the same one. OBS could take the second for the main one, and it would keep it. So a
    /// sequence gives the title again before showing either of them.
    async fn name_zoom_window(&self, context: &Context, source: TvSource) -> Result<(), String> {
        if source == TvSource::JwLibrary {
            return Ok(());
        }
        let _naming = self.naming.lock().await;
        let work = context.clone();
        let result = guarded(async move { zoom_windows::name_second_window(&work.platform, &work.config).await }).await;
        let named = result.clone().map(|_| ());
        self.note_title(WindowRole::ZoomSecond, context.config.windows.zoom_second_title.trim(), result);
        named
    }

    /// Each change is noted, and a problem only once while it lasts.
    fn note_title(&self, role: WindowRole, title: &str, result: Result<Option<String>, String>) {
        let changed = {
            let mut inner = self.inner();
            let window = role.label();
            if let Ok(Some(before)) = &result {
                inner.add_rename(role, format!("La {window} se llamaba «{before}» y ahora «{title}»"));
            }
            let renamed = matches!(result, Ok(Some(_)));
            let problem = result.err();
            let known = if role == WindowRole::JwMedia { &inner.jw_title_problem } else { &inner.zoom_title_problem };
            let other = *known != problem;
            if let Some(problem) = problem.as_ref().filter(|_| other) {
                inner.add_log(LogLevel::Error, format!("Falló: poner el título a la {window}. {problem}"));
            }
            if role == WindowRole::JwMedia {
                inner.jw_title_problem = problem;
            } else {
                inner.zoom_title_problem = problem;
            }
            renamed || other
        };
        if changed {
            self.emit();
        }
    }

    /// Called on a timer, so OBS can be opened after the app or closed and opened again. Never
    /// during a sequence: a step must fail, not wait for OBS to come back.
    pub async fn reconnect(&self) {
        let config = {
            let inner = self.inner();
            if inner.busy() || inner.health.obs.is_ok() {
                return;
            }
            inner.config.clone()
        };
        let mut connected = false;
        self.automatic(Routine::Reconnect, async {
            connected = within(READ_LIMIT, self.platform.obs.reconnect(&config.obs)).await.is_ok();
        })
        .await;
        if connected {
            self.refresh().await;
        }
    }

    /// Connects and takes the shortcuts when the app opens or the settings change.
    pub async fn connect(&self) {
        let config = self.config();
        self.automatic(Routine::Reconnect, async {
            self.apply_shortcuts(&config);
            let _ = within(READ_LIMIT, self.platform.obs.connect(&config.obs)).await;
        })
        .await;
        self.refresh().await;
    }

    fn apply_shortcuts(&self, config: &Config) {
        let Some(shortcuts) = &self.platform.shortcuts else { return };
        let AppliedShortcuts { working, problems } = shortcuts.apply(&config.shortcuts);
        {
            let mut inner = self.inner();
            if problems.is_empty() && inner.warnings.shortcuts.is_empty() && inner.shortcuts == working {
                return;
            }
            inner.shortcuts = working;
            for problem in &problems {
                inner.add_log(LogLevel::Error, problem);
            }
            inner.warnings.shortcuts = problems;
        }
        self.emit();
    }

    pub async fn scenes(&self) -> Result<Vec<String>, String> {
        within(READ_LIMIT, self.platform.obs.scenes()).await.map_err(|error| error.to_string())
    }

    /// Sources of a scene, to choose the ones of the projector in Settings.
    pub async fn scene_sources(&self, scene: &str) -> Result<Vec<String>, String> {
        let sources = within(READ_LIMIT, self.platform.obs.sources(scene)).await;
        let mut sources = sources.map_err(|error| error.to_string())?;
        // A source may be twice in a scene, and the list shows each name once.
        let mut seen = std::collections::HashSet::new();
        sources.retain(|source| seen.insert(source.clone()));
        Ok(sources)
    }

    fn context(&self, config: Config) -> Context {
        Context::new(self.platform.clone(), config, vec![])
    }

    /// "Abrir proyector" in "Revisar sistema" and in the warning about the TVs. Only when it is missing, like
    /// the first step of the TVs.
    pub async fn open_projector(&self) -> Result<(), String> {
        let step = Step::OpenProjector;
        let context = {
            let mut inner = self.inner();
            if inner.busy() {
                return Err("Espera a que termine la acción en curso.".into());
            }
            let context = self.context(inner.config.clone());
            inner.running = Some(RunningStep { label: step.label(&context), number: 1, total: 1 });
            inner.presses += 1;
            context
        };
        self.emit();
        let start = Instant::now();
        self.stop_looking().await;
        let label = step.label(&context);
        let result = run_guarded(step, &context).await;
        self.note_time(&format!("Acción «{label}»"), start, result.is_ok());
        {
            let mut inner = self.inner();
            inner.end_running(result.is_ok());
            match &result {
                Ok(()) => inner.add_log(LogLevel::Ok, label),
                Err(message) => inner.add_log(LogLevel::Error, format!("Falló: {label}. {message}")),
            }
        }
        self.emit();
        // So the warning does not stay until the next look.
        self.watch_tvs().await;
        result
    }

    /// Somebody closed the window. An action in progress ends first. With the projector open on the TVs the
    /// volunteer decides; if that cannot be known, nothing is closed anyway, so the app just closes.
    pub async fn request_close(&self) -> Closing {
        {
            let mut inner = self.inner();
            if inner.leaving {
                return Closing::Now;
            }
            if inner.closing {
                return Closing::Stay;
            }
            inner.closing = true;
        }
        if !self.wait_to_close().await {
            return Closing::Stay;
        }
        let context = self.context(self.config());
        let open = within(READ_LIMIT, context.projectors()).await.is_ok_and(|(_, found)| !found.on_tv.is_empty());
        {
            let mut inner = self.inner();
            inner.closing = false;
            inner.leaving = !open;
            inner.close_question = open;
        }
        self.emit();
        if open {
            Closing::Ask
        } else {
            Closing::Now
        }
    }

    /// Returns whether the app may close now. After a failed step it stays open to show which one.
    pub async fn answer_close(&self, answer: CloseAnswer) -> Result<bool, String> {
        {
            let mut inner = self.inner();
            if inner.closing || inner.leaving {
                return Ok(false);
            }
            inner.close_question = false;
            inner.closing = answer != CloseAnswer::Cancel;
        }
        self.emit();
        // A shortcut may have started something while the question was there.
        if answer == CloseAnswer::Cancel || !self.wait_to_close().await {
            return Ok(false);
        }
        if answer == CloseAnswer::EndZoom {
            // Only for this button.
            self.inner().closing = false;
            self.run_with(Action::EndZoom, |inner| inner.closing = true).await?;
            if !self.nothing_to_read() {
                return Ok(false);
            }
        }
        self.inner().leaving = true;
        Ok(true)
    }

    /// Lets the running action end. `false` if there is something to read, so the app does not close.
    async fn wait_to_close(&self) -> bool {
        if self.inner().running.is_none() {
            return true;
        }
        self.emit();
        loop {
            let changed = self.changed.notified();
            if self.inner().running.is_none() {
                return self.nothing_to_read();
            }
            changed.await;
        }
    }

    /// Whether the action that ended lets the app close. A step that failed already said that it does not.
    fn nothing_to_read(&self) -> bool {
        {
            let mut inner = self.inner();
            if !inner.closing || inner.zoom_task.is_none() {
                return inner.closing;
            }
            inner.closing = false;
            inner.add_log(LogLevel::Info, "La app sigue abierta para que leas lo que falta revisar en Zoom");
        }
        self.emit();
        false
    }

    /// The screens to show in Settings.
    pub async fn displays(&self) -> Result<Vec<Display>, String> {
        within(READ_LIMIT, self.platform.displays.list()).await.map_err(|error| error.to_string())
    }

    /// The windows to choose from in Settings.
    pub async fn windows(&self) -> Result<Vec<WindowInfo>, String> {
        within(READ_LIMIT, self.platform.windows.list()).await.map_err(|error| error.to_string())
    }

    pub async fn save_config(&self, mut config: Config) -> Result<(), String> {
        if let Some(shortcuts) = &self.platform.shortcuts {
            shortcuts.check(&config.shortcuts)?;
        }
        let displays = within(READ_LIMIT, self.platform.displays.list()).await.unwrap_or_default();
        config.displays.update_numbers(&displays);
        config.windows.forget_count();
        {
            let mut inner = self.inner();
            if inner.busy() {
                return Err("Espera a que termine la acción en curso.".into());
            }
            let copy = self.config_file.save(&config)?;
            inner.config = config;
            inner.warnings.settings = None;
            inner.add_log(LogLevel::Info, "Configuración guardada");
            if let Some(copy) = copy {
                inner.add_log(
                    LogLevel::Info,
                    format!("El archivo de configuración que había quedó en {}", copy.display()),
                );
            }
        }
        self.emit();
        self.connect().await;
        Ok(())
    }

    /// Writes the saved settings in a new file of that folder and returns where.
    pub fn export_config(&self, dir: &Path) -> Result<String, String> {
        let config = {
            let inner = self.inner();
            // It would look like a copy of the real ones.
            if inner.warnings.settings.is_some() {
                return Err("No se exportó: la app está usando los valores iniciales, no tu configuración. Guarda primero la configuración.".into());
            }
            inner.config.clone()
        };
        let path = backup::write(&config, dir)
            .map_err(|error| format!("No se pudo guardar el archivo en {}: {error}", dir.display()))?;
        self.inner().add_log(LogLevel::Info, "Configuración exportada");
        self.emit();
        Ok(path.display().to_string())
    }

    /// What an exported file says. The volunteer looks at it and saves it like any other change.
    pub fn read_backup(&self, text: &str) -> Result<Backup, String> {
        self.config_file.read_backup(text, &self.config())
    }

    pub fn save_assignment(&self, names: &[String]) -> Result<(), String> {
        known_people::lock(&self.people).typed(names);
        let changed = self.assignments.add(&this_week(), names)?;
        self.show_saved(changed);
        Ok(())
    }

    pub fn remove_assignment(&self, names: &[String]) -> Result<(), String> {
        known_people::lock(&self.people).typed(names);
        let changed = self.assignments.remove(&this_week(), names)?;
        self.show_saved(changed);
        Ok(())
    }

    fn show_saved(&self, Changed { list, copy }: Changed) {
        {
            let mut inner = self.inner();
            inner.saved_assignments = list;
            inner.warnings.names = None;
            if let Some(copy) = copy {
                inner.add_log(
                    LogLevel::Info,
                    format!("El archivo de nombres guardados que estaba dañado quedó en {}", copy.display()),
                );
            }
        }
        self.emit();
    }
}

/// A bug inside a step must end as a failed step, never as a frozen app.
async fn run_guarded(step: Step, context: &Context) -> Result<(), String> {
    let context = context.clone();
    guarded(async move { step.run(&context).await }).await
}

async fn check_window(context: &Context, source: TvSource) -> Result<(), String> {
    let context = context.clone();
    guarded(async move {
        tv_windows::check(&context.platform, &context.config, source).await.map_err(|error| error.to_string())
    })
    .await
}

async fn guarded<T: Send + 'static>(
    work: impl Future<Output = Result<T, String>> + Send + 'static,
) -> Result<T, String> {
    tokio::spawn(work).await.unwrap_or_else(|_| Err(UNEXPECTED.into()))
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
