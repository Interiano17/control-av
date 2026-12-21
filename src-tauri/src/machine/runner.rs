//! Owns the state. Runs one sequence at a time and tells the interface about every change.

use std::collections::VecDeque;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use specta::Type;

use super::sequences::{steps, within, Context, Step};
use super::state::{Action, AppState, Mode};
use super::zoom_windows;
use crate::assignments::{clean_names, this_week, AssignmentsFile};
use crate::checks::{self, CheckItem, Health};
use crate::config::{Config, ConfigFile};
use crate::names::{resolve, Candidate, Slot};
use crate::platform::desk::Placement;
use crate::platform::{Display, Platform, Sources, WindowInfo};

mod updates;
pub mod window_test;

use updates::{PendingUpdate, UpdateOffer, UpdateStage};

const LOG_LIMIT: usize = 100;
const READ_LIMIT: Duration = Duration::from_secs(5);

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
    pub slots: Vec<Slot>,
    pub saved_assignments: Vec<Vec<String>>,
    pub health: Health,
    /// Newest first.
    pub log: Vec<LogEntry>,
    pub warning: Option<String>,
    /// Why the second Zoom window does not have its title. Gone as soon as it is solved.
    pub zoom_title_problem: Option<String>,
    pub update: Option<UpdateOffer>,
    /// What is left to do in Zoom, when the app does not control it. It blocks nothing.
    pub zoom_task: Option<String>,
    pub sources: Sources,
    /// This is the trial app, which has some options of its own.
    pub trial: bool,
}

struct Inner {
    state: AppState,
    running: Option<RunningStep>,
    names: Vec<String>,
    chosen: Vec<Option<String>>,
    slots: Vec<Slot>,
    /// People in the assignment that was started, until everything is back to normal.
    live: Vec<Candidate>,
    saved_assignments: Vec<Vec<String>>,
    health: Health,
    log: VecDeque<LogEntry>,
    next_log_id: u32,
    config: Config,
    warning: Option<String>,
    zoom_title_problem: Option<String>,
    update: Option<PendingUpdate>,
    zoom_by_hand: bool,
    zoom_task: Option<String>,
}

pub struct Engine {
    platform: Platform,
    ignore_meeting: bool,
    config_file: ConfigFile,
    assignments: AssignmentsFile,
    zoom_placement: Arc<Mutex<Option<Placement>>>,
    tested: window_test::Moved,
    /// Held while the second Zoom window gets its title.
    naming: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
    emitting: Mutex<()>,
    notify: Box<dyn Fn(Snapshot) + Send + Sync>,
}

impl Inner {
    /// A sequence is running, or the app is about to close to update itself.
    fn busy(&self) -> bool {
        self.running.is_some() || self.update.as_ref().is_some_and(|update| update.stage == UpdateStage::Installing)
    }

    fn can(&self, action: Action) -> bool {
        !self.busy()
            && self.state.next(action).is_some()
            && (action != Action::StartAssignment || self.assignees().is_some())
            // An assignment depends on reading the cameras, so it cannot be done halfway.
            && (action != Action::PrepareAssignment || !self.zoom_by_hand)
    }

    /// Everybody in the assignment, only when all the cameras are on.
    fn assignees(&self) -> Option<Vec<Candidate>> {
        if self.slots.is_empty() {
            return None;
        }
        self.slots.iter().map(|slot| slot.ready().cloned()).collect()
    }

    fn add_log(&mut self, level: LogLevel, text: impl Into<String>) {
        self.next_log_id += 1;
        self.log.push_front(LogEntry {
            id: self.next_log_id,
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
            text: text.into(),
            level,
        });
        self.log.truncate(LOG_LIMIT);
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
        let (config, warning) = config_file.load();
        let saved_assignments = assignments.list(&this_week());
        let zoom_by_hand = platform.zoom.is_none();
        Self {
            platform,
            ignore_meeting: false,
            config_file,
            assignments,
            zoom_placement: Arc::default(),
            tested: Arc::default(),
            naming: tokio::sync::Mutex::default(),
            inner: Mutex::new(Inner {
                state: AppState::Idle,
                running: None,
                names: vec![],
                chosen: vec![],
                slots: vec![],
                live: vec![],
                saved_assignments,
                health: Health::default(),
                log: VecDeque::new(),
                next_log_id: 0,
                config,
                warning,
                zoom_title_problem: None,
                update: None,
                zoom_by_hand,
                zoom_task: None,
            }),
            emitting: Mutex::new(()),
            notify: Box::new(notify),
        }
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
            slots: inner.slots.clone(),
            saved_assignments: inner.saved_assignments.clone(),
            health: inner.health,
            log: inner.log.iter().cloned().collect(),
            warning: inner.warning.clone(),
            zoom_title_problem: inner.zoom_title_problem.clone(),
            update: inner.update_offer(),
            zoom_task: inner.zoom_task.clone(),
            sources: self.platform.sources,
            trial: self.platform.trial,
        }
    }

    /// Taking and sending the snapshot under one lock keeps an older one from arriving last.
    fn emit(&self) {
        let _order = self.emitting.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        (self.notify)(self.snapshot());
    }

    /// Runs a button. `Err` means it could not be pressed; a failed step ends in `AppState::Error`.
    pub async fn run(&self, action: Action) -> Result<(), String> {
        if action == Action::PrepareAssignment {
            return Err("Escribe primero los nombres.".into());
        }
        self.run_with(action, |_| {}).await
    }

    pub async fn prepare(&self, names: &[String]) -> Result<(), String> {
        let names = clean_names(names)?;
        self.run_with(Action::PrepareAssignment, |inner| {
            inner.chosen = vec![None; names.len()];
            inner.slots = resolve(&names, &[], &[], "");
            inner.names = names;
        })
        .await?;
        self.refresh().await;
        Ok(())
    }

    async fn run_with(&self, action: Action, start: impl FnOnce(&mut Inner)) -> Result<(), String> {
        // Checking and reserving happen under the same lock, so a double click runs only once.
        let (target, context, plan, labels, by_hand) = {
            let mut inner = self.inner();
            let target = match inner.state.next(action) {
                Some(target) if inner.can(action) => target,
                _ => return Err(format!("\"{}\" no se puede usar en este momento.", action.label())),
            };
            start(&mut inner);
            if action == Action::StartAssignment {
                inner.live = inner.assignees().unwrap_or_default();
            }
            let context = Context {
                platform: self.platform.clone(),
                config: inner.config.clone(),
                assignees: inner.live.clone(),
                zoom_placement: self.zoom_placement.clone(),
            };
            // What the volunteer does in Zoom goes last, once the TVs and OBS are in place.
            let (by_hand, plan): (Vec<Step>, Vec<Step>) = steps(action, inner.live.len())
                .into_iter()
                .partition(|step| inner.zoom_by_hand && step.zoom_task().is_some());
            let labels: Vec<String> = plan.iter().map(|step| step.label(&context)).collect();
            if !by_hand.is_empty() {
                inner.zoom_task = None;
            }
            inner.add_log(LogLevel::Info, action.label());
            if let Some(label) = labels.first() {
                inner.running = Some(RunningStep { label: label.clone(), number: 1, total: plan.len() as u32 });
            }
            (target, context, plan, labels, by_hand)
        };

        for (index, step) in plan.into_iter().enumerate() {
            self.inner().running = Some(RunningStep {
                label: labels[index].clone(),
                number: index as u32 + 1,
                total: labels.len() as u32,
            });
            self.emit();
            match run_guarded(step, &context).await {
                Ok(()) => self.inner().add_log(LogLevel::Ok, &labels[index]),
                Err(message) => {
                    let mut remaining = labels[index..].to_vec();
                    remaining.extend(by_hand.iter().map(|step| step.label(&context)));
                    self.fail(target, remaining, message);
                    return Ok(());
                }
            }
        }

        {
            let mut inner = self.inner();
            inner.running = None;
            inner.state = target.into();
            if let Some(task) = by_hand.iter().find_map(|step| step.zoom_task()) {
                inner.zoom_task = Some(task.into());
            }
            if target == Mode::Idle {
                inner.names.clear();
                inner.chosen.clear();
                inner.slots.clear();
                inner.live.clear();
                *self.zoom_placement.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = None;
            }
        }
        self.emit();
        Ok(())
    }

    fn fail(&self, target: Mode, remaining: Vec<String>, message: String) {
        let mut inner = self.inner();
        let step = remaining.first().cloned().unwrap_or_default();
        inner.running = None;
        inner.add_log(LogLevel::Error, format!("Falló: {step}. {message}"));
        inner.state = AppState::Error { step, message, remaining, target };
        drop(inner);
        self.emit();
    }

    /// "Listo, ya lo hice". The app cannot check it, and the log says so.
    pub fn confirm_zoom_task(&self) {
        {
            let mut inner = self.inner();
            if let Some(task) = inner.zoom_task.take() {
                inner.add_log(LogLevel::Info, format!("Confirmado a mano en Zoom: {task}"));
            }
        }
        self.emit();
    }

    pub async fn choose(&self, slot: usize, participant_id: String) -> Result<(), String> {
        match self.inner().chosen.get_mut(slot) {
            Some(chosen) => *chosen = Some(participant_id),
            None => return Err("Esa persona ya no está en la asignación.".into()),
        }
        self.refresh().await;
        Ok(())
    }

    /// Reads connections and cameras. Called on a timer; the only thing it changes outside the app is
    /// the title of the second Zoom window.
    pub async fn refresh(&self) {
        let (config, names, preparing) = {
            let inner = self.inner();
            if inner.running.is_some() {
                return;
            }
            (inner.config.clone(), inner.names.clone(), inner.state == AppState::AssignmentPreparing)
        };
        let health = checks::health(&self.platform, &config).await;
        // If Zoom cannot be read nobody counts as ready, so the assignment cannot start.
        let participants = match &self.platform.zoom {
            Some(zoom) if preparing => within(READ_LIMIT, zoom.participants()).await.unwrap_or_default(),
            _ => vec![],
        };

        let changed = {
            let mut inner = self.inner();
            let mut changed = inner.health != health;
            match (inner.health.obs, health.obs) {
                (false, true) => inner.add_log(LogLevel::Info, "OBS conectado"),
                (true, false) => inner.add_log(LogLevel::Error, "Se perdió la conexión con OBS"),
                _ => {}
            }
            inner.health = health;
            // The state may have moved on while reading.
            let still_preparing = inner.state == AppState::AssignmentPreparing && inner.running.is_none();
            if preparing && still_preparing && inner.names == names {
                let slots = resolve(&names, &inner.chosen, &participants, &config.zoom.own_name);
                changed |= inner.slots != slots;
                inner.slots = slots;
            }
            changed
        };
        if changed {
            self.emit();
        }
        self.name_second_zoom_window().await;
        self.refresh_update().await;
    }

    /// Never during a sequence. Each change is noted, and a problem only once while it lasts.
    async fn name_second_zoom_window(&self) {
        let Ok(_naming) = self.naming.try_lock() else { return };
        let config = {
            let inner = self.inner();
            if inner.busy() {
                return;
            }
            inner.config.clone()
        };
        let result = zoom_windows::name_second_window(&self.platform, &config).await;
        let changed = {
            let mut inner = self.inner();
            if let Ok(Some(before)) = &result {
                let title = config.windows.zoom_second_title.trim();
                inner.add_log(
                    LogLevel::Ok,
                    format!("La segunda ventana de Zoom se llamaba «{before}» y ahora «{title}»"),
                );
            }
            let renamed = matches!(result, Ok(Some(_)));
            let problem = result.err();
            let other = inner.zoom_title_problem != problem;
            if let Some(problem) = problem.as_ref().filter(|_| other) {
                inner.add_log(
                    LogLevel::Error,
                    format!("Falló: poner el título a la segunda ventana de Zoom. {problem}"),
                );
            }
            inner.zoom_title_problem = problem;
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
            if inner.busy() || inner.health.obs {
                return;
            }
            inner.config.clone()
        };
        if within(READ_LIMIT, self.platform.obs.reconnect(&config.obs)).await.is_ok() {
            self.refresh().await;
        }
    }

    /// Connects and takes the shortcuts when the app opens or the settings change.
    pub async fn connect(&self) {
        let config = self.config();
        self.apply_shortcuts(&config);
        let _ = within(READ_LIMIT, self.platform.obs.connect(&config.obs)).await;
        self.refresh().await;
    }

    fn apply_shortcuts(&self, config: &Config) {
        let Some(shortcuts) = &self.platform.shortcuts else { return };
        let problems = shortcuts.apply(&config.shortcuts);
        if problems.is_empty() {
            return;
        }
        {
            let mut inner = self.inner();
            for problem in &problems {
                inner.add_log(LogLevel::Error, problem);
            }
            let warnings: Vec<String> = inner.warning.take().into_iter().chain(problems).collect();
            inner.warning = Some(warnings.join(" "));
        }
        self.emit();
    }

    pub async fn check_system(&self) -> Vec<CheckItem> {
        // If the app has just opened, the window may still have its old title.
        self.name_second_zoom_window().await;
        let items = checks::check_system(&self.platform, &self.config()).await;
        self.refresh().await;
        items
    }

    pub async fn scenes(&self) -> Vec<String> {
        within(READ_LIMIT, self.platform.obs.scenes()).await.unwrap_or_default()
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
        {
            let mut inner = self.inner();
            if inner.busy() {
                return Err("Espera a que termine la acción en curso.".into());
            }
            self.config_file.save(&config)?;
            inner.config = config;
            inner.warning = None;
            inner.add_log(LogLevel::Info, "Configuración guardada");
        }
        self.emit();
        self.connect().await;
        Ok(())
    }

    pub fn save_assignment(&self, names: &[String]) -> Result<(), String> {
        self.inner().saved_assignments = self.assignments.add(&this_week(), names)?;
        self.emit();
        Ok(())
    }

    pub fn remove_assignment(&self, names: &[String]) -> Result<(), String> {
        self.inner().saved_assignments = self.assignments.remove(&this_week(), names)?;
        self.emit();
        Ok(())
    }
}

/// A bug inside a step must end as a failed step, never as a frozen app.
async fn run_guarded(step: Step, context: &Context) -> Result<(), String> {
    let context = context.clone();
    guarded(async move { step.run(&context).await }).await
}

async fn guarded(work: impl Future<Output = Result<(), String>> + Send + 'static) -> Result<(), String> {
    tokio::spawn(work).await.unwrap_or_else(|_| Err("Ocurrió un error inesperado en la app.".into()))
}

#[cfg(test)]
#[path = "runner_tests.rs"]
mod tests;
