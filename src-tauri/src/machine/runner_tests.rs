//! Whole sequences against the simulated system. Time is paused, so timeouts are instant.

use std::path::PathBuf;

use super::*;
use crate::checks::{CheckItem, CheckStatus, Light};
use crate::config::ShortcutConfig;
use crate::platform::desk::Area;
use crate::platform::mock::{
    display, floating, Change, Fault, FaultKind, MockSystem, SimulatorChange, SIMULATED_IMAGE_SCENE, SIMULATED_JW,
    SIMULATED_JW_MEDIA_TITLE, SIMULATED_JW_SOURCE, SIMULATED_OBS,
};
use crate::platform::{AppliedShortcuts, CaptureTarget, Displays, Obs, Participant, ShortcutKey, Shortcuts, Source};
use crate::storage::test_dir;

const JW: &str = SIMULATED_JW;
const ZOOM: &str = "Zoom principal (simulado)";
const SPEAKER_RENAMED: &str = "Zoom segunda (simulado) - Teles";
/// What the projector shows on the TVs.
const SHOWS_JW: &str = "Proyector: JW Library (captura)";
const SHOWS_SPEAKER: &str = "Proyector: Zoom segunda (captura)";
const SHOWS_ASSIGNMENT: &str = "Proyector: Zoom principal (captura)";
/// What changes a window, as opposed to OBS or Zoom.
const WINDOW_CHANGES: [&str; 6] = ["raise", "move_to", "restore", "rename", "close_projector", "open_projector"];

struct Lab {
    engine: Arc<Engine>,
    system: Arc<MockSystem>,
    seen: Arc<Mutex<Vec<Snapshot>>>,
    dir: PathBuf,
}

impl Lab {
    fn new() -> Self {
        Self::with_config(Config::simulated())
    }

    fn with_config(config: Config) -> Self {
        Self::with_platform(config, |platform| platform)
    }

    fn with_platform(config: Config, edit: impl FnOnce(Platform) -> Platform) -> Self {
        let windows = config.windows.clone();
        let lab = Self::unnamed(config, edit);
        lab.system.name_windows(&windows);
        lab
    }

    /// The windows just opened: the app has not given them their title for OBS yet.
    fn just_opened(config: Config) -> Self {
        Self::unnamed(config, |platform| platform)
    }

    fn unnamed(config: Config, edit: impl FnOnce(Platform) -> Platform) -> Self {
        let system = MockSystem::new(Duration::from_millis(50));
        let seen: Arc<Mutex<Vec<Snapshot>>> = Arc::default();
        let sink = seen.clone();
        let platform = edit(system.platform());
        let dir = test_dir();
        let engine = Engine::new(platform, &dir, config, move |snapshot| sink.lock().unwrap().push(snapshot));
        Self { engine: Arc::new(engine), system, seen, dir }
    }

    /// The app is opened again after closing in any way. Everything outside stays as it was.
    fn reopen(&self) -> Self {
        let engine = Engine::new(self.system.platform(), &self.dir, Config::simulated(), |_| {});
        Self { engine: Arc::new(engine), system: self.system.clone(), seen: Arc::default(), dir: self.dir.clone() }
    }

    /// What the app says it was doing when it was closed.
    fn interrupted(&self) -> Session {
        match self.state() {
            AppState::Interrupted { session: Some(session) } => session,
            state => panic!("{state:?}"),
        }
    }

    fn session_file(&self) -> PathBuf {
        self.dir.join("session.json")
    }

    /// The trial app on Windows: the simulated Zoom stands in for the real one.
    fn trial() -> Self {
        Self::with_platform(Config::simulated(), |platform| Platform {
            sources: Sources { zoom: Source::Real, ..platform.sources },
            trial: true,
            ..platform
        })
    }

    /// Same system, but Zoom is left to the volunteer.
    fn with_zoom_by_hand() -> Self {
        let system = MockSystem::new(Duration::from_millis(50));
        let platform = Platform {
            zoom: None,
            sources: Sources { zoom: Source::ByHand, ..Sources::SIMULATED },
            trial: true,
            ..system.platform()
        };
        system.name_windows(&Config::simulated().windows);
        let dir = test_dir();
        let engine = Engine::new(platform, &dir, Config::simulated(), |_| {});
        Self { engine: Arc::new(engine), system, seen: Arc::default(), dir }
    }

    /// Zoom is read, as in the trial app before it can spotlight, but spotlights are by hand.
    fn reading_zoom() -> Self {
        let system = MockSystem::new(Duration::from_millis(50));
        let platform = Platform {
            sources: Sources { zoom: Source::ByHand, ..Sources::SIMULATED },
            trial: true,
            ..system.platform()
        };
        system.name_windows(&Config::simulated().windows);
        let dir = test_dir();
        let engine = Engine::new(platform, &dir, Config::simulated(), |_| {});
        Self { engine: Arc::new(engine), system, seen: Arc::default(), dir }
    }

    fn state(&self) -> AppState {
        self.engine.snapshot().state
    }

    fn on_tv(&self) -> String {
        self.system.simulator_state().on_tv
    }

    fn scene(&self) -> String {
        self.system.simulator_state().scene
    }

    fn camera(&self, id: &str, on: bool) {
        self.system.simulate(SimulatorChange::Camera { id: id.into(), on });
    }

    async fn run(&self, action: Action) {
        self.engine.run(action).await.unwrap();
    }

    /// Reaches a state through the same buttons a volunteer would use.
    async fn go_to(&self, mode: Mode) {
        match mode {
            Mode::Idle => {}
            Mode::SpeakerOnTv => self.run(Action::PutSpeaker).await,
            Mode::ImageShown => {
                self.run(Action::PutSpeaker).await;
                self.run(Action::ShowImage).await;
            }
            Mode::ZoomEnded => self.run(Action::EndZoom).await,
            Mode::AssignmentPreparing | Mode::AssignmentLive => {
                self.camera("jose", true);
                self.camera("maria", true);
                self.engine.prepare(&["José Ramírez".into(), "María Torres".into()]).await.unwrap();
                if mode == Mode::AssignmentLive {
                    self.run(Action::StartAssignment).await;
                }
            }
        }
        assert_eq!(self.state(), mode.into());
        self.system.take_changes();
    }

    fn assert_normal(&self) {
        assert_eq!(self.state(), AppState::Idle);
        assert_eq!(self.on_tv(), SHOWS_JW);
        self.assert_calm();
    }

    /// As it stays for the rest of the meeting: JW Library itself, without projector.
    fn assert_zoom_ended(&self) {
        assert_eq!(self.state(), AppState::ZoomEnded);
        assert!([JW, SIMULATED_JW_MEDIA_TITLE].contains(&self.on_tv().as_str()), "{}", self.on_tv());
        assert!(!self.system.simulator_state().projector_open);
        self.assert_calm();
    }

    fn assert_calm(&self) {
        assert_eq!(self.scene(), "Discursante");
        assert!(self.system.spotlighted().is_empty());
        assert_eq!(self.system.main_zoom_placement().display, 1);
        assert!(self.engine.snapshot().slots.is_empty());
    }

    /// Everything that "Revisar sistema" found, once it ends.
    async fn check_system(&self) -> Vec<CheckItem> {
        let last = Mutex::new(None);
        self.engine.check_system(|check| *last.lock().unwrap() = Some(check.clone())).await.unwrap();
        let check: SystemCheck = last.into_inner().unwrap().unwrap();
        assert_eq!(check.stage, CheckStage::Done);
        check.items
    }

    fn check(&self, items: &[CheckItem], label: &str) -> (CheckStatus, String) {
        let item = items.iter().find(|item| item.label == label).unwrap_or_else(|| panic!("{label}"));
        (item.status, item.detail.clone())
    }

    fn changes_to_windows(&self) -> Vec<Change> {
        let changes = self.system.take_changes();
        changes.into_iter().filter(|change| WINDOW_CHANGES.contains(&change.what)).collect()
    }
}

const MODES: [Mode; 6] =
    [Mode::Idle, Mode::SpeakerOnTv, Mode::ImageShown, Mode::AssignmentPreparing, Mode::AssignmentLive, Mode::ZoomEnded];

/// Every button that runs steps, with the state it starts from.
const SEQUENCES: [(Mode, Action); 11] = [
    (Mode::Idle, Action::PutSpeaker),
    (Mode::SpeakerOnTv, Action::ShowImage),
    (Mode::ImageShown, Action::HideImage),
    (Mode::SpeakerOnTv, Action::EndSpeech),
    (Mode::AssignmentPreparing, Action::StartAssignment),
    (Mode::AssignmentLive, Action::EndAssignment),
    (Mode::ImageShown, Action::Restore),
    (Mode::AssignmentLive, Action::Restore),
    (Mode::ImageShown, Action::EndZoom),
    (Mode::AssignmentLive, Action::EndZoom),
    // It opens the projector again.
    (Mode::ZoomEnded, Action::PutSpeaker),
];

#[tokio::test(start_paused = true)]
async fn case_one_shows_and_hides_an_image() {
    let lab = Lab::new();
    lab.run(Action::PutSpeaker).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));

    lab.run(Action::ShowImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::ImageShown, SHOWS_JW));
    assert_eq!(lab.scene(), "Audio y video");
    assert_eq!(lab.system.spotlighted(), ["own"]);

    lab.run(Action::HideImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
    assert_eq!(lab.scene(), "Discursante");
    assert!(lab.system.spotlighted().is_empty());

    lab.run(Action::EndSpeech).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn case_two_runs_an_assignment_for_two() {
    let lab = Lab::new();
    let before = lab.system.main_zoom_placement();
    lab.camera("jose", true);
    lab.engine.prepare(&["jose ramirez".into(), "Hna. Maria Torres".into()]).await.unwrap();
    assert!(!lab.engine.snapshot().allowed.contains(&Action::StartAssignment), "one camera is still off");
    assert!(lab.engine.run(Action::StartAssignment).await.is_err());

    lab.camera("maria", true);
    wait_seconds(&lab, 2).await;
    assert!(lab.engine.snapshot().allowed.contains(&Action::StartAssignment));

    lab.run(Action::StartAssignment).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::AssignmentLive, SHOWS_ASSIGNMENT));
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);

    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
    assert_eq!(lab.system.main_zoom_placement(), before, "no window moves");
}

#[tokio::test(start_paused = true)]
async fn the_second_person_is_added_after_a_pause() {
    async fn time_to_start(people: &[&str], pause: u32) -> Duration {
        let mut config = Config::simulated();
        config.timing.spotlight_pause_ms = pause;
        let lab = Lab::with_config(config);
        lab.camera("jose", true);
        lab.camera("maria", true);
        lab.engine.prepare(&people.iter().map(|name| name.to_string()).collect::<Vec<_>>()).await.unwrap();
        let start = tokio::time::Instant::now();
        lab.run(Action::StartAssignment).await;
        assert_eq!(lab.state(), AppState::AssignmentLive);
        start.elapsed()
    }
    let two = ["José Ramírez", "María Torres"];
    let waited = time_to_start(&two, 1000).await - time_to_start(&two, 0).await;
    assert_eq!(waited, Duration::from_secs(1));
    assert_eq!(time_to_start(&two[..1], 1000).await, time_to_start(&two[..1], 0).await, "one person never waits");
}

#[tokio::test(start_paused = true)]
async fn a_second_spotlight_that_zoom_ignores_is_not_tried_again() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentPreparing).await;
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 1 }) });
    lab.run(Action::StartAssignment).await;
    let AppState::Error { step, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Destacar en Zoom a Hna. María Torres");
    let added = lab.system.take_changes().iter().filter(|change| change.what == "add_spotlight").count();
    assert_eq!(added, 1);
}

#[tokio::test(start_paused = true)]
async fn an_assignment_for_one_can_use_the_second_window() {
    let mut config = Config::simulated();
    config.zoom.assignment_window = crate::config::ZoomWindow::Second;
    config.obs.sources.assignment = config.obs.sources.speaker.clone();
    let lab = Lab::with_config(config);
    let items = lab.check_system().await;
    assert_eq!(lab.check(&items, "Capturas de Zoom en OBS").0, CheckStatus::Ok);
    lab.camera("jose", true);
    lab.engine.prepare(&["José".into(), " ".into()]).await.unwrap();
    lab.run(Action::StartAssignment).await;
    assert_eq!((lab.on_tv().as_str(), lab.system.spotlighted()), (SHOWS_SPEAKER, vec!["jose".to_string()]));
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn the_volunteer_chooses_between_similar_names() {
    let lab = Lab::new();
    lab.camera("ana", true);
    lab.camera("ana2", true);
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    assert!(!lab.engine.snapshot().allowed.contains(&Action::StartAssignment));
    lab.engine.choose(0, "ana2".into()).await.unwrap();
    lab.run(Action::StartAssignment).await;
    assert_eq!(lab.system.spotlighted(), ["ana2"]);
}

#[tokio::test(start_paused = true)]
async fn buttons_that_do_not_apply_are_rejected() {
    for mode in MODES {
        let lab = Lab::new();
        lab.go_to(mode).await;
        let allowed = lab.engine.snapshot().allowed;
        for action in Action::ALL.into_iter().filter(|action| !allowed.contains(action)) {
            assert!(lab.engine.run(action).await.is_err(), "{mode:?} {action:?}");
        }
        assert_eq!(lab.state(), mode.into());
        assert!(lab.system.take_changes().is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn every_failure_stops_the_sequence_and_explains_it() {
    for (mode, action) in SEQUENCES {
        let lab = Lab::new();
        lab.go_to(mode).await;
        let target = lab.state().next(action).unwrap();
        lab.run(action).await;
        let total = lab.system.take_changes().len() as u32;
        assert!(total > 0);

        for after in 0..total {
            for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
                let case = format!("{mode:?} {action:?} change {after} {kind:?}");
                let lab = Lab::new();
                lab.go_to(mode).await;
                lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after }) });
                lab.run(action).await;

                let AppState::Error { step, message, remaining, target: manual } = lab.state() else {
                    // Doing nothing is harmless when that change was not needed, for example setting the
                    // scene that was already on. It only counts if everything really ended in place.
                    assert_eq!(kind, FaultKind::NoEffect, "{case}");
                    match target {
                        Mode::Idle => lab.assert_normal(),
                        Mode::ZoomEnded => lab.assert_zoom_ended(),
                        _ => panic!("{case}: it should have failed"),
                    }
                    continue;
                };
                assert_eq!(manual, target, "{case}");
                assert_eq!(remaining.first(), Some(&step), "{case}");
                assert!(!message.is_empty(), "{case}");
                let changes = lab.system.take_changes().len() as u32;
                assert!(changes <= total, "{case}");
                if kind != FaultKind::NoEffect {
                    assert_eq!(changes, after + 1, "{case}: nothing may run after the failure");
                }
                let snapshot = lab.engine.snapshot();
                assert_eq!(snapshot.running, None, "{case}");
                assert_eq!(
                    snapshot.allowed,
                    [Action::Restore, Action::EndZoom, Action::Retry, Action::ConfirmManual],
                    "{case}"
                );
                assert_eq!(snapshot.log[0].level, LogLevel::Error, "{case}");

                // Either way out must work.
                lab.run(Action::ConfirmManual).await;
                assert_eq!(lab.state(), target.into(), "{case}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_failed_step_can_be_tried_again_and_the_rest_follows() {
    for (mode, action) in SEQUENCES {
        let whole = Lab::new();
        whole.go_to(mode).await;
        whole.run(action).await;
        let total = whole.system.take_changes().len() as u32;

        for after in 0..total {
            for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
                let case = format!("{mode:?} {action:?} change {after} {kind:?}");
                let lab = Lab::new();
                lab.go_to(mode).await;
                lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after }) });
                lab.run(action).await;
                let AppState::Error { step, remaining, .. } = lab.state() else { continue };

                // Still broken: it stops at the same step, and nothing is lost.
                lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
                lab.run(Action::Retry).await;
                let AppState::Error { step: again, remaining: left, .. } = lab.state() else { panic!("{case}") };
                assert_eq!((again, left), (step, remaining), "{case}");

                lab.system.simulate(SimulatorChange::Fault { fault: None });
                lab.run(Action::Retry).await;
                assert_eq!(lab.state(), whole.state(), "{case}");
                assert_eq!((lab.on_tv(), lab.scene()), (whole.on_tv(), whole.scene()), "{case}");
                assert_eq!(lab.system.spotlighted(), whole.system.spotlighted(), "{case}");
                assert!(!lab.engine.snapshot().allowed.contains(&Action::Retry), "{case}");
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn trying_again_does_not_repeat_what_was_done() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentPreparing).await;
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 1 }) });
    lab.run(Action::StartAssignment).await;
    lab.system.simulate(SimulatorChange::Fault { fault: None });
    lab.system.take_changes();

    lab.run(Action::Retry).await;
    assert_eq!(lab.state(), AppState::AssignmentLive);
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);
    let changes = lab.system.take_changes();
    assert_eq!(changes.iter().filter(|change| change.what == "add_spotlight").count(), 1);
    assert!(changes.iter().all(|change| change.what != "spotlight"), "the first one stays as it was");

    // It still knows who takes part.
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn trying_again_what_was_done_by_hand_changes_nothing() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 3 }) });
    lab.run(Action::ShowImage).await;
    let AppState::Error { step, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Destacar nuestra cámara en Zoom");
    lab.system.simulate(SimulatorChange::Fault { fault: None });
    let (platform, config) = (lab.system.platform(), lab.engine.config());
    let own = crate::machine::sequences::own_participant(&platform, &config).await.unwrap();
    platform.zoom.unwrap().spotlight(&config, &own.id).await.unwrap();

    lab.run(Action::Retry).await;
    assert_eq!((lab.state(), lab.system.spotlighted()), (AppState::ImageShown, vec![own.id]));
}

#[tokio::test(start_paused = true)]
async fn trying_again_also_waits_for_the_window_of_the_tvs() {
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    lab.run(Action::PutSpeaker).await;
    lab.system.simulate(SimulatorChange::Fault { fault: None });
    let failed = lab.state();
    lab.system.take_changes();

    lab.system.minimize(SPEAKER_RENAMED, true);
    let told = lab.engine.run(Action::Retry).await.unwrap_err();
    assert!(told.contains("vuelve a pulsar «Intentar este paso otra vez»"), "{told}");
    assert_eq!((lab.state(), lab.system.take_changes()), (failed, vec![]), "it can still be tried");

    lab.system.minimize(SPEAKER_RENAMED, false);
    lab.run(Action::Retry).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
}

#[tokio::test(start_paused = true)]
async fn restore_works_after_any_failure() {
    for (mode, action) in SEQUENCES {
        for after in 0..4 {
            let lab = Lab::new();
            lab.go_to(mode).await;
            lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after }) });
            lab.run(action).await;
            lab.system.simulate(SimulatorChange::Fault { fault: None });
            lab.run(Action::Restore).await;
            lab.assert_normal();
        }
    }
}

#[tokio::test(start_paused = true)]
async fn restore_works_from_every_state() {
    // After "Terminar con Zoom" there is nothing to restore.
    for mode in MODES.into_iter().filter(|mode| *mode != Mode::ZoomEnded) {
        let lab = Lab::new();
        lab.go_to(mode).await;
        lab.run(Action::Restore).await;
        lab.assert_normal();
    }
}

#[tokio::test(start_paused = true)]
async fn the_timer_screen_is_never_touched() {
    for (mode, action) in SEQUENCES {
        let lab = Lab::new();
        lab.go_to(mode).await;
        lab.run(action).await;
        for change in lab.system.take_changes() {
            assert!(!change.displays.contains(&3), "{action:?}: {change:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_double_click_runs_once() {
    let lab = Lab::new();
    let (first, second) = tokio::join!(lab.engine.run(Action::PutSpeaker), lab.engine.run(Action::PutSpeaker));
    assert!(first.is_ok() && second.is_err());
    // One shown and one hidden.
    assert_eq!(lab.system.take_changes().len(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_interface_sees_progress_with_every_button_disabled() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.seen.lock().unwrap().clear();
    lab.run(Action::ShowImage).await;
    let seen = lab.seen.lock().unwrap();
    let progress: Vec<_> =
        seen.iter().filter_map(|shot| shot.running.as_ref().map(|step| (step.number, step.total))).collect();
    assert_eq!(progress, [(1, 4), (2, 4), (3, 4), (4, 4)]);
    assert!(seen.iter().filter(|shot| shot.running.is_some()).all(|shot| shot.allowed.is_empty()));
    assert_eq!(seen.last().unwrap().state, AppState::ImageShown);
}

#[tokio::test(start_paused = true)]
async fn work_already_done_by_hand_is_not_an_error() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    lab.camera("jose", false);
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn missing_settings_are_explained() {
    let lab = Lab::with_config(Config::default());
    let problem = lab.engine.run(Action::PutSpeaker).await.unwrap_err();
    assert!(problem.contains("Configuración"), "{problem}");
    lab.run(Action::EndZoom).await;
    assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("Configuración")));
}

#[tokio::test(start_paused = true)]
async fn the_system_check_reports_each_problem() {
    let lab = Lab::new();
    assert!(lab.check_system().await.iter().all(|item| item.status == CheckStatus::Ok));
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.system.simulate(SimulatorChange::TvConnected { on: false });
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    let failed: Vec<String> = lab
        .check_system()
        .await
        .into_iter()
        .filter(|item| item.status == CheckStatus::Problem)
        .map(|item| item.label)
        .collect();
    assert_eq!(
        failed,
        [
            "Pantallas",
            "OBS",
            "Escenas de OBS",
            "Cámara virtual de OBS",
            "Fuentes del proyector",
            // Without the TVs it cannot be on them.
            "Proyector de OBS",
            "Reunión de Zoom",
            // Out of a meeting there is nobody to read.
            "Panel de participantes",
            "Nuestra cámara en Zoom",
            "Menú de Zoom",
            "Segunda ventana de Zoom",
            "Ventana multimedia de JW Library",
            "Capturas de Zoom en OBS",
            "Capturas de JW Library en OBS",
        ]
    );
    let health = lab.engine.snapshot().health;
    assert!(health.lights().iter().all(|(_, light)| !light.is_ok()), "{health:?}");
    // Under each light, the reason of that part.
    let reasons = health.lights().map(|(_, light)| reason(light));
    assert_eq!(reasons[0], crate::platform::PlatformError::ObsDisconnected.to_string());
    assert!(reasons[1].contains("reunión") && reasons[2].contains("pantalla de las teles"), "{reasons:?}");
    assert!(reasons[3].contains("Hay 3 y deberían ser 4"), "{reasons:?}");
}

#[tokio::test(start_paused = true)]
async fn settings_survive_a_restart() {
    let dir = test_dir();
    let system = MockSystem::new(Duration::ZERO);
    let open = || Engine::new(system.platform(), &dir, Config::simulated(), |_| {});
    let mut config = Config::simulated();
    config.obs.image_scene = "Partes".into();
    let engine = open();
    engine.save_config(config.clone()).await.unwrap();
    engine.save_assignment(&["Ana".into()]).unwrap();

    let reopened = open();
    assert_eq!(reopened.config(), config);
    assert_eq!(reopened.snapshot().saved_assignments, [["Ana".to_string()]]);
}

fn offer(lab: &Lab) -> UpdateOffer {
    lab.engine.snapshot().update.expect("there should be an update")
}

/// An update was found and Zoom is closed. Only a real Zoom can block it.
async fn lab_with_update() -> Lab {
    let lab = Lab::trial();
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    lab.engine.check_for_update().await;
    assert_eq!(offer(&lab).blocked, None);
    lab.system.take_changes();
    lab
}

fn update_changes(lab: &Lab) -> Vec<&'static str> {
    lab.system.take_changes().into_iter().map(|change| change.what).filter(|what| what.contains("update")).collect()
}

#[tokio::test(start_paused = true)]
async fn an_update_is_only_installed_when_asked() {
    let lab = lab_with_update().await;
    lab.engine.refresh().await;
    assert!(update_changes(&lab).is_empty());

    lab.seen.lock().unwrap().clear();
    lab.engine.install_update().await.unwrap();
    assert_eq!(update_changes(&lab), ["download_update", "install_update"]);
    assert_eq!(lab.engine.snapshot().update, None);
    let seen = lab.seen.lock().unwrap();
    let installing = seen
        .iter()
        .find(|shot| shot.update.as_ref().is_some_and(|update| update.stage == UpdateStage::Installing))
        .unwrap();
    assert!(installing.allowed.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_dismissed_update_goes_away() {
    let lab = lab_with_update().await;
    lab.engine.dismiss_update();
    assert_eq!(lab.engine.snapshot().update, None);
    assert!(lab.engine.install_update().await.is_err());
    assert!(update_changes(&lab).is_empty());
}

#[tokio::test(start_paused = true)]
async fn without_internet_the_app_works_the_same() {
    for kind in [FaultKind::Error, FaultKind::Hang] {
        let lab = Lab::new();
        lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after: 0 }) });
        lab.engine.check_for_update().await;
        let snapshot = lab.engine.snapshot();
        assert_eq!((snapshot.update, snapshot.state), (None, AppState::Idle));
        assert_eq!(snapshot.log[0].level, LogLevel::Info);
        lab.run(Action::PutSpeaker).await;
        assert_eq!(lab.state(), AppState::SpeakerOnTv);
    }
}

#[tokio::test(start_paused = true)]
async fn a_meeting_blocks_the_installation() {
    let lab = lab_with_update().await;
    // It starts just before pressing the button, without time for a refresh.
    lab.system.simulate(SimulatorChange::InMeeting { on: true });
    assert!(lab.engine.install_update().await.is_err());
    assert!(offer(&lab).blocked.unwrap().contains("reunión"));
    assert!(update_changes(&lab).is_empty());

    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    lab.engine.refresh().await;
    assert_eq!(offer(&lab).blocked, None);
}

#[tokio::test(start_paused = true)]
async fn only_a_simulated_meeting_is_ignored() {
    // Always in a meeting, as in the published app.
    let lab = Lab::new();
    lab.engine.check_for_update().await;
    assert_eq!(offer(&lab).blocked, None);
    lab.run(Action::PutSpeaker).await;
    assert!(lab.engine.install_update().await.is_err(), "the state still blocks it");

    let real = Lab::trial();
    real.engine.check_for_update().await;
    assert!(offer(&real).blocked.unwrap().contains("reunión"));
}

#[tokio::test(start_paused = true)]
async fn an_update_is_never_installed_outside_the_normal_state() {
    for mode in MODES.into_iter().filter(|mode| *mode != Mode::Idle) {
        let lab = lab_with_update().await;
        lab.system.simulate(SimulatorChange::InMeeting { on: true });
        lab.go_to(mode).await;
        lab.system.simulate(SimulatorChange::InMeeting { on: false });
        assert!(lab.engine.install_update().await.is_err(), "{mode:?}");
        assert!(update_changes(&lab).is_empty(), "{mode:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_update_never_interrupts_an_action() {
    let lab = lab_with_update().await;
    let (action, install) = tokio::join!(lab.engine.run(Action::PutSpeaker), lab.engine.install_update());
    assert!(action.is_ok() && install.is_err());
    assert!(update_changes(&lab).is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_update_is_not_installed_while_the_app_closes() {
    let lab = lab_with_update().await;
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    assert_eq!(lab.engine.answer_close(CloseAnswer::LeaveOpen).await, Ok(true));
    assert!(lab.engine.install_update().await.is_err());
    assert!(update_changes(&lab).is_empty());
}

#[tokio::test(start_paused = true)]
async fn what_happens_during_the_download_stops_the_installation() {
    let lab = lab_with_update().await;
    let start_speech = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert_eq!(offer(&lab).stage, UpdateStage::Downloading);
        lab.run(Action::PutSpeaker).await;
    };
    let (install, ()) = tokio::join!(lab.engine.install_update(), start_speech);
    assert!(install.is_err());
    assert_eq!(lab.state(), AppState::SpeakerOnTv);
    assert_eq!(update_changes(&lab), ["download_update"]);

    let lab = lab_with_update().await;
    let start_meeting = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        lab.system.simulate(SimulatorChange::InMeeting { on: true });
    };
    let (install, ()) = tokio::join!(lab.engine.install_update(), start_meeting);
    assert!(install.unwrap_err().contains("reunión"));
    assert_eq!(offer(&lab).stage, UpdateStage::Available);
    assert_eq!(update_changes(&lab), ["download_update"]);
}

#[tokio::test(start_paused = true)]
async fn nothing_can_start_while_installing() {
    let lab = lab_with_update().await;
    let press_buttons = async {
        // The simulated download takes 50 ms and the installation another 50.
        tokio::time::sleep(Duration::from_millis(75)).await;
        assert_eq!(offer(&lab).stage, UpdateStage::Installing);
        assert!(lab.engine.run(Action::PutSpeaker).await.is_err());
        assert!(lab.engine.save_config(Config::simulated()).await.is_err());
        assert!(lab.engine.install_update().await.is_err());
        lab.engine.dismiss_update();
        assert_eq!(offer(&lab).stage, UpdateStage::Installing);
    };
    let (install, ()) = tokio::join!(lab.engine.install_update(), press_buttons);
    install.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_failed_update_can_be_tried_again() {
    for after in 0..2 {
        for kind in [FaultKind::Error, FaultKind::Hang] {
            // Only a download can hang: the real installation is one call to Windows.
            if (after, kind) == (1, FaultKind::Hang) {
                continue;
            }
            let lab = lab_with_update().await;
            lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after }) });
            assert!(lab.engine.install_update().await.is_err());
            assert_eq!(offer(&lab).stage, UpdateStage::Available);
            let snapshot = lab.engine.snapshot();
            assert_eq!(snapshot.log[0].level, LogLevel::Error);
            assert!(snapshot.allowed.contains(&Action::PutSpeaker));
            lab.engine.install_update().await.unwrap();
        }
    }
}

#[tokio::test(start_paused = true)]
async fn case_one_works_with_zoom_by_hand() {
    let lab = Lab::with_zoom_by_hand();
    let task = || lab.engine.snapshot().zoom_task;
    lab.run(Action::PutSpeaker).await;
    assert_eq!(task(), None);

    lab.run(Action::ShowImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::ImageShown, SHOWS_JW));
    assert_eq!(lab.scene(), "Audio y video");
    assert!(task().unwrap().contains("destaca nuestra cámara"));
    assert!(lab.system.spotlighted().is_empty(), "the app must not touch Zoom");

    // Taking the image down does not depend on having confirmed.
    lab.run(Action::HideImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
    assert!(task().unwrap().contains("quita el destacado"));

    // A button that has nothing to do with Zoom does not hide what is still pending.
    lab.run(Action::EndSpeech).await;
    assert!(task().unwrap().contains("quita el destacado"));
    lab.engine.confirm_zoom_task();
    assert_eq!(task(), None);
    assert!(lab.engine.snapshot().log[0].text.starts_with("Confirmado a mano"));
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn restore_reminds_about_the_spotlight_by_hand() {
    let lab = Lab::with_zoom_by_hand();
    lab.go_to(Mode::ImageShown).await;
    lab.run(Action::Restore).await;
    lab.assert_normal();
    assert!(lab.engine.snapshot().zoom_task.unwrap().contains("destacado"));
}

#[tokio::test(start_paused = true)]
async fn a_failure_also_lists_what_is_done_by_hand_in_zoom() {
    let lab = Lab::with_zoom_by_hand();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.run(Action::ShowImage).await;
    let AppState::Error { remaining, .. } = lab.state() else { panic!("it should fail") };
    assert_eq!(
        remaining,
        ["Mostrar JW Library en las teles", "Cambiar OBS a la escena con la imagen", "Destacar nuestra cámara en Zoom"]
    );
    // The list already says it.
    assert_eq!(lab.engine.snapshot().zoom_task, None);
    lab.run(Action::ConfirmManual).await;
    assert_eq!((lab.state(), lab.engine.snapshot().zoom_task), (AppState::ImageShown, None));
}

#[tokio::test(start_paused = true)]
async fn trying_again_reminds_about_what_is_done_by_hand_in_zoom() {
    let lab = Lab::with_zoom_by_hand();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.run(Action::ShowImage).await;
    lab.system.simulate(SimulatorChange::ObsConnected { on: true });
    lab.run(Action::Retry).await;
    assert_eq!(lab.state(), AppState::ImageShown);
    assert_eq!(lab.engine.snapshot().zoom_task.as_deref(), Step::SpotlightOwn.zoom_task());
}

#[tokio::test(start_paused = true)]
async fn assignments_wait_until_the_app_can_read_zoom() {
    let lab = Lab::with_zoom_by_hand();
    assert!(!lab.engine.snapshot().allowed.contains(&Action::PrepareAssignment));
    assert!(lab.engine.prepare(&["Ana".into()]).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn the_system_check_asks_the_volunteer_to_look_at_zoom() {
    let lab = Lab::with_zoom_by_hand();
    let items = lab.check_system().await;
    assert!(items.iter().all(|item| item.status != CheckStatus::Problem));
    let by_hand: Vec<_> =
        items.iter().filter(|item| item.status == CheckStatus::ByHand).map(|item| item.label.as_str()).collect();
    assert_eq!(by_hand, ["Reunión de Zoom", "Nuestra cámara en Zoom"]);
    assert_eq!(lab.engine.snapshot().health.zoom, Light::ByHand);
}

#[tokio::test(start_paused = true)]
async fn obs_can_go_away_and_come_back() {
    let lab = Lab::new();
    lab.engine.connect().await;
    assert!(lab.engine.snapshot().health.obs.is_ok());

    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.engine.refresh().await;
    lab.engine.reconnect().await;
    let snapshot = lab.engine.snapshot();
    assert!(!snapshot.health.obs.is_ok());
    assert_eq!((snapshot.state, snapshot.log[0].level), (AppState::Idle, LogLevel::Error));

    lab.system.simulate(SimulatorChange::ObsConnected { on: true });
    lab.engine.reconnect().await;
    assert!(lab.engine.snapshot().health.obs.is_ok());
}

#[tokio::test(start_paused = true)]
async fn without_the_timer_settings_no_button_moves_a_window() {
    let mut config = Config::simulated();
    config.timer.program.clear();
    for (projector, action) in [(true, Action::EndZoom), (false, Action::PutSpeaker), (false, Action::Restore)] {
        let lab = Lab::with_config(config.clone());
        lab.system.simulate(SimulatorChange::ProjectorOpen { on: projector });
        lab.run(action).await;
        let state = lab.state();
        assert!(matches!(&state, AppState::Error { message, .. } if message.contains("timer")), "{action:?} {state:?}");
        assert!(lab.changes_to_windows().is_empty(), "{action:?}");
    }
    let items = Lab::with_config(config).check_system().await;
    let timer = items.iter().find(|item| item.label == "Timer").unwrap();
    assert_eq!(timer.status, CheckStatus::Problem);
}

#[tokio::test(start_paused = true)]
async fn the_system_check_notices_that_the_timer_program_is_another_one() {
    let mut config = Config::simulated();
    config.timer.program = "Viejo".into();
    let items = Lab::with_config(config).check_system().await;
    let timer = items.iter().find(|item| item.label == "Timer").unwrap();
    assert!(timer.status == CheckStatus::Problem && timer.detail.contains("Viejo"));
}

#[tokio::test(start_paused = true)]
async fn windows_can_be_tested_one_by_one_in_the_trial_app() {
    use crate::config::WindowRole::{JwMedia, ZoomMain};
    use window_test::WindowTest::{MoveToTv, PutBack, Raise};

    let lab = Lab::with_zoom_by_hand();
    // They are the way of the TVs without the projector, kept in case it fails at the congregation.
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    let before = lab.system.main_zoom_placement();
    assert!(lab.engine.test_window(ZoomMain, PutBack).await.is_err(), "nothing was moved yet");
    for test in [MoveToTv, MoveToTv, Raise] {
        lab.engine.test_window(ZoomMain, test).await.unwrap();
        assert_eq!(lab.engine.shown_on_tv().await, Ok(Some(ZOOM.into())));
    }
    lab.engine.test_window(ZoomMain, PutBack).await.unwrap();
    assert_eq!(lab.system.main_zoom_placement(), before);
    lab.engine.test_window(JwMedia, Raise).await.unwrap();
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::Idle, SIMULATED_JW_MEDIA_TITLE));

    for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
        lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after: 0 }) });
        assert!(lab.engine.test_window(ZoomMain, MoveToTv).await.is_err());
        let snapshot = lab.engine.snapshot();
        assert_eq!((snapshot.state, snapshot.running), (AppState::Idle, None));
        assert_eq!(snapshot.log[0].level, LogLevel::Error);
    }
    lab.system.take_changes();
    lab.run(Action::PutSpeaker).await;
    assert!(lab.engine.test_window(JwMedia, Raise).await.is_err(), "it would contradict the state");
    assert!(Lab::new().engine.test_window(JwMedia, Raise).await.is_err(), "only in the trial app");
}

fn renames(lab: &Lab) -> usize {
    lab.system.take_changes().iter().filter(|change| change.what == "rename").count()
}

fn title_problem(lab: &Lab) -> Option<String> {
    lab.engine.snapshot().zoom_title_problem
}

fn reason(light: &Light) -> String {
    match light {
        Light::Problem { reason } => reason.clone(),
        light => panic!("{light:?}"),
    }
}

fn errors(lab: &Lab) -> usize {
    lab.engine.snapshot().log.iter().filter(|entry| entry.level == LogLevel::Error).count()
}

#[tokio::test(start_paused = true)]
async fn the_second_zoom_window_keeps_its_title() {
    let lab = Lab::just_opened(Config::simulated());
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.engine.refresh().await;
    let entry = lab.engine.snapshot().log[0].clone();
    assert!(entry.text.contains(SPEAKER_RENAMED) && entry.level == LogLevel::Ok, "{entry:?}");
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 1, "only when it is needed");

    // Zoom may open it again with the old one.
    lab.run(Action::PutSpeaker).await;
    assert_eq!(lab.on_tv(), SHOWS_SPEAKER);
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    lab.engine.refresh().await;
    assert_eq!((renames(&lab), title_problem(&lab)), (0, None), "one window alone is not a problem");
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: true });
    lab.engine.refresh().await;
    assert_eq!((renames(&lab), errors(&lab)), (1, 0));
}

#[tokio::test(start_paused = true)]
async fn a_title_that_cannot_be_set_is_shown_until_it_is_solved() {
    for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
        let lab = Lab::just_opened(Config::simulated());
        for _ in 0..2 {
            lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after: 0 }) });
            lab.engine.refresh().await;
            assert!(title_problem(&lab).is_some(), "{kind:?}");
            assert_eq!(errors(&lab), 1, "{kind:?}: the same problem is noted once");
        }
        // It blocks nothing, and it is tried again.
        assert_eq!(lab.state(), AppState::Idle);
        assert!(lab.engine.snapshot().allowed.contains(&Action::PutSpeaker));
        lab.engine.refresh().await;
        assert_eq!(title_problem(&lab), None, "{kind:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn with_any_doubt_no_zoom_window_is_renamed() {
    type Edit = fn(&mut Config);
    let cases: [(&str, Edit, Option<&str>); 6] = [
        ("Zoom changed its toolbar", |c| c.windows.zoom_toolbar_class = "Otra".into(), Some("no distingue")),
        ("the main one already has that title", |c| c.windows.zoom_second_title = ZOOM.into(), Some("principal")),
        ("another program was chosen", |c| c.windows.zoom_second.process = "Otro".into(), Some("mismo programa")),
        ("nobody knows where the timer is", |c| c.timer.program.clear(), Some("timer")),
        ("nothing was chosen yet", |c| c.windows.zoom_second = Default::default(), None),
        ("without a title to give", |c| c.windows.zoom_second_title = " ".into(), None),
    ];
    for (case, edit, expected) in cases {
        let mut config = Config::simulated();
        edit(&mut config);
        let lab = Lab::just_opened(config);
        lab.system.simulate(SimulatorChange::JwOpen { on: false });
        lab.engine.refresh().await;
        assert_eq!(renames(&lab), 0, "{case}");
        let problem = title_problem(&lab);
        assert_eq!(problem.is_some(), expected.is_some(), "{case}: {problem:?}");
        assert!(problem.unwrap_or_default().contains(expected.unwrap_or_default()), "{case}");
        let items = lab.check_system().await;
        let second = items.iter().find(|item| item.label == "Segunda ventana de Zoom").unwrap();
        assert_eq!(second.status, CheckStatus::Problem, "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_title_waits_until_a_sequence_ends() {
    let lab = Lab::just_opened(Config::simulated());
    let refresh = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(lab.engine.snapshot().running.is_some());
        lab.engine.refresh().await;
        assert!(lab.engine.check_system(|_| {}).await.is_err());
    };
    tokio::join!(lab.run(Action::Restore), refresh);
    assert_eq!(renames(&lab), 0);
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 2, "the one of Zoom and the one of JW Library");
}

#[tokio::test(start_paused = true)]
async fn the_system_check_looks_at_both_zoom_windows() {
    let lab = Lab::just_opened(Config::simulated());
    let check = async |label: &str| {
        let items = lab.check_system().await;
        items.into_iter().find(|item| item.label == label).map(|item| (item.status, item.detail)).unwrap()
    };
    let (status, detail) = check("Segunda ventana de Zoom").await;
    assert!(status == CheckStatus::Ok && detail.contains(SPEAKER_RENAMED), "{detail}");
    assert_eq!(check("Ventana principal de Zoom").await, (CheckStatus::Ok, "Abierta, en la pantalla 1".into()));

    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    let (status, detail) = check("Segunda ventana de Zoom").await;
    assert!(status == CheckStatus::Problem && detail.contains("monitores duales"), "{detail}");

    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: true });
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 0 }) });
    let (status, detail) = check("Segunda ventana de Zoom").await;
    assert!(status == CheckStatus::Problem && detail.contains("debe llamarse"), "{detail}");
}

fn jw_problem(lab: &Lab) -> Option<String> {
    lab.engine.snapshot().jw_title_problem
}

/// Only JW Library is named in these tests.
fn jw_lab() -> Lab {
    let lab = Lab::just_opened(Config::simulated());
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    lab
}

#[tokio::test(start_paused = true)]
async fn the_jw_window_of_the_tvs_keeps_its_title() {
    let lab = jw_lab();
    lab.engine.refresh().await;
    let entry = lab.engine.snapshot().log[0].clone();
    assert!(entry.text.contains(&format!("«{JW}» y ahora «{SIMULATED_JW_MEDIA_TITLE}»")), "{entry:?}");
    assert_eq!(entry.level, LogLevel::Ok);
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 1, "only when it is needed");

    // Closed and opened again, it has the old one. Meanwhile, the main one alone is not a problem.
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.engine.refresh().await;
    assert_eq!((renames(&lab), jw_problem(&lab)), (0, None));
    assert!(!lab.engine.snapshot().health.jw.is_ok(), "the main window is not the one for the TVs");
    lab.system.simulate(SimulatorChange::JwOpen { on: true });
    lab.system.edit_main_jw(|main| {
        (main.minimized, main.program, main.inner) = (true, String::new(), None);
    });
    lab.engine.refresh().await;
    assert_eq!((renames(&lab), errors(&lab)), (1, 0));
    assert!(lab.engine.snapshot().health.jw.is_ok());
}

#[tokio::test(start_paused = true)]
async fn a_jw_title_that_cannot_be_set_is_shown_until_it_is_solved() {
    for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
        let lab = jw_lab();
        for _ in 0..2 {
            lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after: 0 }) });
            lab.engine.refresh().await;
            assert!(jw_problem(&lab).is_some(), "{kind:?}");
            assert_eq!((errors(&lab), title_problem(&lab)), (1, None), "{kind:?}");
        }
        assert!(lab.engine.snapshot().allowed.contains(&Action::PutSpeaker), "it blocks nothing");
        lab.engine.refresh().await;
        assert_eq!(jw_problem(&lab), None, "{kind:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn with_any_doubt_no_jw_window_is_renamed_or_raised() {
    let lab = jw_lab();
    // Both on the TVs.
    lab.system.edit_main_jw(|main| {
        let area = display(4).area();
        (main.frame, main.bounds, main.normal) = (area, area, area);
    });
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 0);
    assert!(jw_problem(&lab).unwrap().contains("Hay 2 ventanas"));
    assert!(!lab.engine.snapshot().health.jw.is_ok());
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, "Ventana multimedia de JW Library");
    assert!(status == CheckStatus::Problem && detail.contains("mueve la principal"), "{detail}");
    lab.run(Action::EndZoom).await;
    assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("Hay 2 ventanas")));
    assert!(lab.changes_to_windows().iter().all(|change| change.what == "close_projector"));
}

#[tokio::test(start_paused = true)]
async fn without_the_settings_or_the_tvs_there_is_no_jw_title_to_warn_about() {
    type Edit = fn(&mut Config);
    let cases: [(&str, Edit); 2] = [
        ("nothing was chosen yet", |c| c.windows.jw_media = Default::default()),
        ("without a title to give", |c| c.windows.jw_media_title = " ".into()),
    ];
    for (case, edit) in cases {
        let mut config = Config::simulated();
        edit(&mut config);
        let lab = Lab::just_opened(config);
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
        let items = lab.check_system().await;
        assert_eq!((renames(&lab), jw_problem(&lab)), (0, None), "{case}");
        for label in ["Ventana multimedia de JW Library", "Capturas de JW Library en OBS"] {
            let (status, detail) = lab.check(&items, label);
            assert!(status == CheckStatus::Problem && detail.contains("Configuración"), "{case}: {detail}");
        }
    }
    let lab = jw_lab();
    lab.system.simulate(SimulatorChange::TvConnected { on: false });
    lab.engine.refresh().await;
    assert_eq!((renames(&lab), jw_problem(&lab)), (0, None));
}

#[tokio::test(start_paused = true)]
async fn the_system_check_reads_what_each_jw_capture_looks_for() {
    let label = "Capturas de JW Library en OBS";
    let old = CaptureTarget { title: JW.into(), program: format!("{SIMULATED_JW}.exe"), by_title: true };

    let lab = Lab::new();
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, label);
    assert!(status == CheckStatus::Ok && detail.contains(SIMULATED_JW_MEDIA_TITLE), "{detail}");
    assert!(!detail.contains("revísala"), "{detail}");
    let (status, detail) = lab.check(&items, "Ventana multimedia de JW Library");
    assert!(status == CheckStatus::Ok && detail.contains(SIMULATED_JW_MEDIA_TITLE), "{detail}");

    // The one of the projector.
    lab.system.edit_capture(SIMULATED_JW_SOURCE, |target| *target = old.clone());
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, label);
    assert!(status == CheckStatus::Problem && detail.contains("debe buscar"), "{detail}");

    // Another one, only in the scene that goes to Zoom with the image.
    let lab = Lab::new();
    lab.system.add_capture(SIMULATED_IMAGE_SCENE, "Imagen", old);
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, label);
    assert!(status == CheckStatus::Problem && detail.contains("«Imagen»"), "{detail}");

    // Captures of other programs in that scene do not matter, and one that is not seen is said.
    let mut config = Config::simulated();
    config.obs.image_scene = "Partes".into();
    let lab = Lab::with_config(config);
    let reloj = CaptureTarget { title: "Reloj".into(), program: "reloj.exe".into(), by_title: false };
    lab.system.add_capture("Partes", "Reloj", reloj);
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, label);
    assert!(status == CheckStatus::Ok && detail.contains("«Partes»") && detail.contains("revísala"), "{detail}");
}

type Edit = fn(&MockSystem);
/// What can be wrong with the second window of Zoom, and with the one of JW Library for the TVs.
const SECOND_PROBLEMS: [(Edit, &str); 2] = [
    (|system| system.simulate(SimulatorChange::SecondWindowOpen { on: false }), "monitores duales"),
    (|system| system.minimize(SPEAKER_RENAMED, true), "minimizada"),
];
const JW_PROBLEMS: [(Edit, &str); 3] = [
    (|system| system.simulate(SimulatorChange::JwOpen { on: false }), "Ábrela"),
    (|system| system.minimize(SIMULATED_JW_MEDIA_TITLE, true), "sin minimizar"),
    (reopen_jw, SIMULATED_JW_MEDIA_TITLE),
];

/// Opened again, with its first title.
fn reopen_second(system: &MockSystem) {
    system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    system.simulate(SimulatorChange::SecondWindowOpen { on: true });
}

fn reopen_jw(system: &MockSystem) {
    system.simulate(SimulatorChange::JwOpen { on: false });
    system.simulate(SimulatorChange::JwOpen { on: true });
}

fn tv_problem(lab: &Lab) -> Option<String> {
    lab.engine.snapshot().tv_problem.map(|problem| problem.text)
}

/// The button changes nothing and says why. Once its window is fine, it works.
async fn assert_does_not_start(config: Config, mode: Mode, action: Action, (edit, expected): (Edit, &str)) {
    let case = format!("{action:?} {expected}");
    let lab = Lab::with_config(config.clone());
    lab.go_to(mode).await;
    edit(&lab.system);
    let before = lab.engine.snapshot();
    let (scene, spotlighted) = (lab.scene(), lab.system.spotlighted());
    let saved = std::fs::read(lab.session_file()).ok();

    let problem = lab.engine.run(action).await.unwrap_err();
    assert!(problem.contains(expected) && problem.contains(action.label()), "{case}: {problem}");
    assert!(lab.system.take_changes().is_empty(), "{case}");
    assert_eq!((lab.scene(), lab.system.spotlighted()), (scene, spotlighted), "{case}");
    assert_eq!(std::fs::read(lab.session_file()).ok(), saved, "{case}");
    let after = lab.engine.snapshot();
    assert_eq!((after.state, after.running, after.allowed), (before.state, None, before.allowed), "{case}");
    assert_eq!(after.slots.len(), before.slots.len(), "{case}");
    assert_eq!((after.log[0].level, after.log.len()), (LogLevel::Error, before.log.len() + 1), "{case}");

    reopen_second(&lab.system);
    reopen_jw(&lab.system);
    lab.system.minimize(ZOOM, false);
    lab.system.name_windows(&config.windows);
    lab.run(action).await;
    assert!(!matches!(lab.state(), AppState::Error { .. }), "{case}: {:?}", lab.state());
}

#[tokio::test(start_paused = true)]
async fn a_button_does_not_start_without_the_window_it_puts_on_the_tvs() {
    for problem in SECOND_PROBLEMS {
        assert_does_not_start(Config::simulated(), Mode::Idle, Action::PutSpeaker, problem).await;
        assert_does_not_start(Config::simulated(), Mode::ImageShown, Action::HideImage, problem).await;
    }
    for problem in JW_PROBLEMS {
        assert_does_not_start(Config::simulated(), Mode::SpeakerOnTv, Action::ShowImage, problem).await;
    }
}

#[tokio::test(start_paused = true)]
async fn an_assignment_needs_the_window_that_obs_shows() {
    use crate::config::ZoomWindow;

    let (mode, action) = (Mode::AssignmentPreparing, Action::StartAssignment);
    // The main one.
    assert_does_not_start(Config::simulated(), mode, action, (|system| system.minimize(ZOOM, true), "minimizada"))
        .await;
    let lab = Lab::new();
    lab.go_to(mode).await;
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    lab.run(action).await;
    assert_eq!(lab.on_tv(), SHOWS_ASSIGNMENT, "it does not need the second one");

    // The second one, because it was chosen or because both use the same source.
    let mut chosen = Config::simulated();
    chosen.zoom.assignment_window = ZoomWindow::Second;
    let mut same_source = Config::simulated();
    same_source.obs.sources.assignment = same_source.obs.sources.speaker.clone();
    for problem in SECOND_PROBLEMS {
        assert_does_not_start(chosen.clone(), mode, action, problem).await;
        assert_does_not_start(same_source.clone(), mode, action, problem).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_button_waiting_for_its_window_is_already_reserved() {
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    let (first, second) = tokio::join!(lab.engine.run(Action::PutSpeaker), lab.engine.run(Action::PutSpeaker));
    assert!(first.unwrap_err().contains("monitores duales"));
    assert!(second.unwrap_err().contains("en este momento"));
    assert_eq!(errors(&lab), 1);
}

#[tokio::test(start_paused = true)]
async fn a_window_that_closes_halfway_stops_before_changing_the_tvs() {
    let lab = Lab::new();
    lab.go_to(Mode::ImageShown).await;
    let close = async {
        while lab.engine.snapshot().running.is_none_or(|step| step.number < 2) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    };
    tokio::join!(lab.run(Action::HideImage), close);
    let AppState::Error { message, remaining, target, .. } = lab.state() else { panic!("{:?}", lab.state()) };
    assert!(message.contains("monitores duales"), "{message}");
    assert_eq!((remaining.len(), target), (1, Mode::SpeakerOnTv));
    assert_eq!(lab.on_tv(), SHOWS_JW);
}

/// Seen with the real Zoom on 2026-12-28: the button started with the title in place, and it was gone two
/// seconds later, after taking the spotlight away.
#[tokio::test(start_paused = true)]
async fn an_image_is_hidden_even_if_zoom_takes_the_title_back() {
    let lab = Lab::new();
    lab.system.take_title_back();
    lab.go_to(Mode::ImageShown).await;
    lab.system.take_changes();
    lab.run(Action::HideImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
    // Showing it had also changed a spotlight.
    assert_eq!((renames(&lab), errors(&lab)), (2, 0), "before starting and before changing the TVs");
}

/// The buttons that need the title of the second window, with the settings of each one. The last one shows
/// the main window, and OBS would not tell it apart from a second one with the same title.
fn need_the_title() -> [(Config, Mode, Action); 5] {
    let mut chosen = Config::simulated();
    chosen.zoom.assignment_window = crate::config::ZoomWindow::Second;
    let mut same_source = Config::simulated();
    same_source.obs.sources.assignment = same_source.obs.sources.speaker.clone();
    [
        (Config::simulated(), Mode::Idle, Action::PutSpeaker),
        (Config::simulated(), Mode::ImageShown, Action::HideImage),
        (chosen, Mode::AssignmentPreparing, Action::StartAssignment),
        (same_source, Mode::AssignmentPreparing, Action::StartAssignment),
        (Config::simulated(), Mode::AssignmentPreparing, Action::StartAssignment),
    ]
}

#[tokio::test(start_paused = true)]
async fn a_button_gives_the_second_window_its_title_before_starting() {
    for (config, mode, action) in need_the_title() {
        let lab = Lab::with_config(config);
        lab.go_to(mode).await;
        reopen_second(&lab.system);
        lab.system.take_changes();
        lab.run(action).await;
        assert!(!matches!(lab.state(), AppState::Error { .. }), "{action:?}: {:?}", lab.state());
        assert_eq!((renames(&lab), errors(&lab)), (1, 0), "{action:?}");
        let log = lab.engine.snapshot().log;
        assert!(log.iter().any(|entry| entry.text.contains(&format!("y ahora «{SPEAKER_RENAMED}»"))), "{log:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_button_does_not_start_if_the_title_cannot_be_set() {
    for (config, mode, action) in need_the_title() {
        for kind in [FaultKind::Error, FaultKind::NoEffect, FaultKind::Hang] {
            let case = format!("{action:?} {kind:?}");
            let lab = Lab::with_config(config.clone());
            lab.go_to(mode).await;
            reopen_second(&lab.system);
            lab.system.take_changes();
            let before = (lab.state(), lab.scene(), lab.system.spotlighted());
            lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind, after: 0 }) });
            let problem = lab.engine.run(action).await.unwrap_err();
            assert!(problem.contains(SPEAKER_RENAMED), "{case}: {problem}");
            assert!(title_problem(&lab).is_some(), "{case}: it is seen in red");
            assert!(lab.system.take_changes().iter().all(|change| change.what == "rename"), "{case}");
            assert_eq!((lab.state(), lab.scene(), lab.system.spotlighted()), before, "{case}");
        }
    }
}

/// The title comes back once, before starting, and the second time it cannot be set.
#[tokio::test(start_paused = true)]
async fn the_tvs_do_not_change_if_the_title_is_lost_halfway_and_cannot_be_set() {
    let lab = Lab::new();
    lab.go_to(Mode::ImageShown).await;
    lab.system.take_title_back();
    let fail = async {
        // The scene is already changing, so the next thing is the title.
        while lab.engine.snapshot().running.is_none_or(|step| step.number < 2) {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    };
    tokio::join!(lab.run(Action::HideImage), fail);
    let AppState::Error { message, remaining, target, .. } = lab.state() else { panic!("{:?}", lab.state()) };
    assert!(message.contains(SPEAKER_RENAMED), "{message}");
    assert_eq!((remaining.len(), target), (1, Mode::SpeakerOnTv));
    assert_eq!(lab.on_tv(), SHOWS_JW);
    assert!(title_problem(&lab).is_some());
}

#[tokio::test(start_paused = true)]
async fn the_buttons_that_do_not_show_a_window_of_zoom_leave_the_title() {
    let ways = [
        (Mode::SpeakerOnTv, Action::ShowImage),
        (Mode::SpeakerOnTv, Action::EndSpeech),
        (Mode::SpeakerOnTv, Action::Restore),
        (Mode::SpeakerOnTv, Action::EndZoom),
        (Mode::AssignmentLive, Action::EndAssignment),
    ];
    for (mode, action) in ways {
        let lab = Lab::new();
        lab.go_to(mode).await;
        reopen_second(&lab.system);
        lab.system.take_changes();
        lab.run(action).await;
        assert!(!matches!(lab.state(), AppState::Error { .. }), "{action:?}: {:?}", lab.state());
        assert_eq!(renames(&lab), 0, "{action:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_assignment_starts_even_if_zoom_takes_the_title_back() {
    let [_, _, chosen, same_source, main] = need_the_title();
    for ((config, ..), shows) in [(chosen, SHOWS_ASSIGNMENT), (same_source, SHOWS_SPEAKER), (main, SHOWS_ASSIGNMENT)] {
        let lab = Lab::with_config(config);
        lab.system.take_title_back();
        lab.go_to(Mode::AssignmentPreparing).await;
        lab.system.take_changes();
        lab.run(Action::StartAssignment).await;
        assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::AssignmentLive, shows));
        let changes: Vec<_> = lab.system.take_changes().iter().map(|change| change.what).collect();
        // Right before OBS looks for the window, and not only before starting.
        assert_eq!(changes, ["spotlight", "add_spotlight", "rename", "show_source", "show_source"]);
        assert_eq!(errors(&lab), 0);
    }
}

/// With the same title in both windows, OBS could show the second one.
#[tokio::test(start_paused = true)]
async fn an_assignment_in_the_main_window_stops_if_the_title_is_lost_halfway_and_cannot_be_set() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentPreparing).await;
    lab.system.take_title_back();
    // The two spotlights work, and the title is what fails.
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 2 }) });
    lab.run(Action::StartAssignment).await;
    let AppState::Error { message, remaining, target, .. } = lab.state() else { panic!("{:?}", lab.state()) };
    assert!(message.contains(SPEAKER_RENAMED) && message.contains("principal"), "{message}");
    assert_eq!((remaining.len(), target), (1, Mode::AssignmentLive));
    assert_eq!(lab.on_tv(), SHOWS_JW);
}

#[tokio::test(start_paused = true)]
async fn going_back_to_jw_library_only_warns() {
    let ways = [
        (Mode::SpeakerOnTv, Action::EndSpeech),
        (Mode::AssignmentLive, Action::EndAssignment),
        (Mode::ImageShown, Action::Restore),
    ];
    for (mode, action) in ways {
        for (edit, expected) in JW_PROBLEMS {
            let lab = Lab::new();
            lab.go_to(mode).await;
            edit(&lab.system);
            lab.run(action).await;
            assert_eq!(lab.state(), AppState::Idle, "{action:?} {expected}");
            // Opened again, the simulated window is above the projector.
            assert!([SHOWS_JW, JW].contains(&lab.on_tv().as_str()), "{}", lab.on_tv());
            assert!(lab.system.spotlighted().is_empty());
            assert!(tv_problem(&lab).unwrap().contains(expected), "{action:?} {expected}");
            assert_eq!(errors(&lab), 1);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_warning_goes_away_when_the_window_is_back_or_another_button_starts() {
    let closed = async || {
        let lab = Lab::new();
        lab.go_to(Mode::SpeakerOnTv).await;
        lab.system.simulate(SimulatorChange::JwOpen { on: false });
        lab.run(Action::EndSpeech).await;
        lab.engine.refresh().await;
        assert!(tv_problem(&lab).is_some(), "it stays while the window is closed");
        lab
    };
    let lab = closed().await;
    lab.system.simulate(SimulatorChange::JwOpen { on: true });
    // The app names the window first.
    lab.engine.refresh().await;
    assert_eq!(tv_problem(&lab), None);
    assert_eq!(lab.seen.lock().unwrap().last().unwrap().tv_problem, None, "the interface knows");

    let lab = closed().await;
    lab.run(Action::PutSpeaker).await;
    assert_eq!(tv_problem(&lab), None);

    // A button that does not start leaves it.
    let lab = closed().await;
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    assert!(lab.engine.run(Action::PutSpeaker).await.is_err());
    assert!(tv_problem(&lab).is_some());
}

#[tokio::test(start_paused = true)]
async fn ending_zoom_without_the_window_of_jw_library_still_fails() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.run(Action::EndZoom).await;
    assert!(matches!(lab.state(), AppState::Error { target: Mode::ZoomEnded, .. }));
    assert_eq!(tv_problem(&lab), None, "the failed step already says it");
}

fn key(action: Action, key: &str) -> ShortcutKey {
    ShortcutKey { action, key: key.into() }
}

/// Keys that were asked for, and one that another program already uses.
#[derive(Default)]
struct FakeShortcuts {
    applied: Mutex<Vec<ShortcutConfig>>,
}

impl Shortcuts for FakeShortcuts {
    fn check(&self, config: &ShortcutConfig) -> Result<(), String> {
        if config.show_image == "mala" {
            return Err("Esa tecla no es válida.".into());
        }
        Ok(())
    }

    fn apply(&self, config: &ShortcutConfig) -> AppliedShortcuts {
        self.applied.lock().unwrap().push(config.clone());
        let mut applied =
            AppliedShortcuts { working: vec![key(Action::HideImage, &config.hide_image)], problems: vec![] };
        if config.show_image == "F1" {
            applied.problems.push("La tecla F1 no funciona.".into());
        } else {
            applied.working.push(key(Action::ShowImage, &config.show_image));
        }
        applied
    }
}

#[tokio::test(start_paused = true)]
async fn shortcuts_change_when_the_settings_are_saved() {
    let shortcuts = Arc::new(FakeShortcuts::default());
    let system = MockSystem::new(Duration::ZERO);
    let platform = Platform { shortcuts: Some(shortcuts.clone()), ..system.platform() };
    let told = Arc::new(Mutex::new(vec![]));
    let heard = told.clone();
    let engine = Engine::new(platform, &test_dir(), Config::simulated(), move |snapshot| {
        heard.lock().unwrap().push(snapshot.shortcuts);
    });
    assert_eq!(engine.snapshot().shortcuts, []);

    // A key that is taken is explained and not written on its button, and the app works the same.
    engine.connect().await;
    let snapshot = engine.snapshot();
    assert_eq!(snapshot.shortcuts, [key(Action::HideImage, "F2")]);
    assert!(snapshot.warning.unwrap().contains("F1"));
    assert!(snapshot.log.iter().any(|entry| entry.level == LogLevel::Error && entry.text.contains("F1")));
    engine.run(Action::PutSpeaker).await.unwrap();
    assert_eq!(engine.snapshot().state, AppState::SpeakerOnTv);

    let mut config = engine.config();
    config.shortcuts.show_image = "mala".into();
    assert!(engine.save_config(config.clone()).await.is_err());
    assert_eq!(engine.config().shortcuts.show_image, "F1", "nothing was saved");
    assert_eq!(shortcuts.applied.lock().unwrap().len(), 1, "the keys in use did not change");

    config.shortcuts.show_image = "F9".into();
    engine.save_config(config.clone()).await.unwrap();
    assert_eq!(shortcuts.applied.lock().unwrap().last(), Some(&config.shortcuts));
    assert_eq!(engine.snapshot().warning, None);
    let both = [key(Action::HideImage, "F2"), key(Action::ShowImage, "F9")];
    assert_eq!(engine.snapshot().shortcuts, both);

    // Changing only which keys work is told too.
    config.shortcuts.show_image = "F10".into();
    engine.save_config(config).await.unwrap();
    assert_eq!(told.lock().unwrap().last().unwrap()[1], key(Action::ShowImage, "F10"));
}

#[tokio::test(start_paused = true)]
async fn the_settings_are_exported_and_come_back_without_changing_anything() {
    let dir = test_dir();
    let engine = Engine::new(MockSystem::new(Duration::ZERO).platform(), &dir, Config::simulated(), |_| {});
    let mut config = engine.config();
    config.timing.step_seconds = 33;
    config.obs.password = "secreta".into();
    engine.save_config(config.clone()).await.unwrap();

    let downloads = test_dir();
    let path = engine.export_config(&downloads).unwrap();
    assert!(PathBuf::from(&path).starts_with(&downloads));
    let text = std::fs::read_to_string(path).unwrap();
    assert!(!text.contains("secreta"));
    // A folder that cannot be used.
    assert!(engine.export_config(&dir.join("config.json")).unwrap_err().contains("No se pudo guardar"));

    let mut other = config.clone();
    other.timing.step_seconds = 12;
    engine.save_config(other.clone()).await.unwrap();
    assert_eq!(engine.read_backup(&text).unwrap().config, config);
    assert_eq!(engine.config(), other, "it only fills the form");
}

#[tokio::test(start_paused = true)]
async fn the_first_values_are_not_exported_as_if_they_were_the_settings() {
    let dir = test_dir();
    std::fs::write(dir.join("config.json"), "{ roto").unwrap();
    let engine = Engine::new(MockSystem::new(Duration::ZERO).platform(), &dir, Config::simulated(), |_| {});
    let downloads = test_dir();
    assert!(engine.export_config(&downloads).unwrap_err().contains("valores iniciales"));
    assert_eq!(std::fs::read_dir(downloads).unwrap().count(), 0);
}

/// Another projector of OBS, on a screen or filling it.
fn projector(id: u64, on: u32) -> crate::platform::desk::OpenWindow {
    let window = floating(id, "Proyector - Fuente: Teles", SIMULATED_OBS, display(on).area());
    crate::platform::desk::OpenWindow { topmost: true, ..window }
}

#[tokio::test(start_paused = true)]
async fn ending_zoom_leaves_jw_library_without_the_projector() {
    let lab = Lab::new();
    lab.go_to(Mode::ImageShown).await;
    lab.run(Action::EndZoom).await;
    lab.assert_zoom_ended();
    let changes = lab.system.take_changes();
    let closed: Vec<_> = changes.iter().filter(|change| change.what == "close_projector").collect();
    assert_eq!(closed.len(), 1);
    assert_eq!(closed[0].displays, [4]);
    assert_eq!(lab.engine.snapshot().allowed, [Action::PutSpeaker, Action::PrepareAssignment, Action::EndZoom]);

    // Zoom may be needed again: the projector comes back on the TVs, by their place and not their number.
    lab.run(Action::PutSpeaker).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
    let opened: Vec<_> =
        lab.system.take_changes().into_iter().filter(|change| change.what == "open_projector").collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].displays, [4]);
}

#[tokio::test(start_paused = true)]
async fn the_projector_is_opened_only_when_it_is_missing() {
    let lab = Lab::new();
    lab.run(Action::PutSpeaker).await;
    assert!(lab.changes_to_windows().is_empty(), "it was already open");

    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    lab.run(Action::EndSpeech).await;
    lab.assert_normal();
    assert_eq!(lab.changes_to_windows().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn with_any_doubt_no_projector_is_opened_or_closed() {
    // One somewhere else and none on the TVs: maybe OBS put it on the wrong screen.
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    lab.system.open_window(projector(20, 2));
    lab.run(Action::PutSpeaker).await;
    assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("pantalla 2")));
    assert!(lab.changes_to_windows().is_empty());

    // Two on the TVs: the app does not know which one to close.
    let lab = Lab::new();
    lab.system.open_window(projector(20, 4));
    lab.run(Action::PutSpeaker).await;
    assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("2 proyectores")));
    lab.run(Action::EndZoom).await;
    assert!(matches!(lab.state(), AppState::Error { step, .. } if step == "Cerrar el proyector de OBS"));
    assert!(lab.changes_to_windows().is_empty());
    assert!(lab.system.simulator_state().projector_open);

    // One on the TVs and another elsewhere: the TVs work, the check warns, and only the one of the TVs closes.
    let lab = Lab::new();
    lab.system.open_window(projector(20, 2));
    lab.run(Action::PutSpeaker).await;
    assert_eq!(lab.on_tv(), SHOWS_SPEAKER);
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, "Proyector de OBS");
    assert!(status == CheckStatus::Problem && detail.contains("pantalla 2"), "{detail}");
    lab.run(Action::EndZoom).await;
    lab.assert_zoom_ended();
    assert_eq!(lab.engine.windows().await.unwrap().iter().filter(|window| window.display == Some(2)).count(), 2);
}

#[tokio::test(start_paused = true)]
async fn the_system_check_offers_to_open_the_projector() {
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    let items = lab.check_system().await;
    let item = items.iter().find(|item| item.label == "Proyector de OBS").unwrap();
    assert_eq!((item.status, item.fix), (CheckStatus::Problem, Some(crate::checks::CheckFix::OpenProjector)));

    lab.engine.open_projector().await.unwrap();
    assert_eq!(lab.on_tv(), SHOWS_JW);
    assert_eq!(lab.engine.snapshot().log[0].level, LogLevel::Ok);
    let items = lab.check_system().await;
    assert_eq!(lab.check(&items, "Proyector de OBS"), (CheckStatus::Ok, "Abierto en las teles".into()));
    lab.system.take_changes();
    lab.engine.open_projector().await.unwrap();
    assert!(lab.changes_to_windows().is_empty(), "never a second one");

    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 0 }) });
    assert!(lab.engine.open_projector().await.is_err());
    assert_eq!(lab.engine.snapshot().log[0].level, LogLevel::Error);
}

#[tokio::test(start_paused = true)]
async fn the_system_check_reads_what_each_zoom_capture_looks_for() {
    let mut config = Config::simulated();
    config.windows.zoom_second_title = "Otro título".into();
    let lab = Lab::with_config(config);
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, "Capturas de Zoom en OBS");
    assert!(status == CheckStatus::Problem && detail.contains("debe buscar «Otro título»"), "{detail}");

    let mut config = Config::simulated();
    config.zoom.assignment_window = crate::config::ZoomWindow::Second;
    let lab = Lab::with_config(config);
    let items = lab.check_system().await;
    let (status, detail) = lab.check(&items, "Capturas de Zoom en OBS");
    assert!(status == CheckStatus::Problem && detail.contains(ZOOM) && detail.contains(SPEAKER_RENAMED), "{detail}");
    assert!(lab.system.take_changes().iter().all(|change| change.what == "rename"), "it only reads OBS");

    let mut config = Config::simulated();
    config.obs.sources.speaker = "Otra".into();
    let lab = Lab::with_config(config);
    let items = lab.check_system().await;
    assert_eq!(lab.check(&items, "Fuentes del proyector").0, CheckStatus::Problem);
}

#[tokio::test(start_paused = true)]
async fn closing_the_app_with_the_projector_open_asks_first() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    assert!(lab.engine.snapshot().close_question);
    assert_eq!(lab.engine.answer_close(CloseAnswer::Cancel).await, Ok(false));
    assert!(!lab.engine.snapshot().close_question);
    assert!(lab.system.take_changes().is_empty(), "nothing without asking");

    // If a step fails the app stays open, so the volunteer sees which one.
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    assert_eq!(lab.engine.answer_close(CloseAnswer::EndZoom).await, Ok(false));
    assert!(matches!(lab.state(), AppState::Error { target: Mode::ZoomEnded, .. }));

    lab.run(Action::Restore).await;
    assert_eq!(lab.engine.answer_close(CloseAnswer::EndZoom).await, Ok(true));
    lab.assert_zoom_ended();
    assert_eq!(lab.engine.request_close().await, Closing::Now);
    assert!(!lab.engine.snapshot().close_question);

    // Once the volunteer said to leave it open, closing does not ask again.
    let lab = Lab::new();
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    assert_eq!(lab.engine.answer_close(CloseAnswer::LeaveOpen).await, Ok(true));
    assert_eq!(lab.engine.request_close().await, Closing::Now);
    assert!(lab.system.take_changes().is_empty(), "nothing without asking");
}

/// Presses a button and closes the window of the app while it runs.
async fn close_during(lab: &Lab, action: Action) -> Closing {
    let closing = async {
        assert!(lab.engine.snapshot().running.is_some());
        let closing = lab.engine.request_close().await;
        assert_eq!(lab.engine.snapshot().running, None, "it waits");
        closing
    };
    tokio::join!(lab.engine.run(action), closing).1
}

#[tokio::test(start_paused = true)]
async fn closing_waits_for_the_action_in_progress() {
    // With the projector open it asks, but later.
    let lab = Lab::new();
    assert_eq!(close_during(&lab, Action::PutSpeaker).await, Closing::Ask);
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
    let seen = lab.seen.lock().unwrap().clone();
    assert!(seen.iter().any(|snapshot| snapshot.closing));
    assert!(seen.iter().all(|snapshot| !(snapshot.running.is_some() && snapshot.close_question)), "one at a time");
    let snapshot = lab.engine.snapshot();
    assert!(snapshot.close_question && !snapshot.closing);

    let lab = Lab::new();
    assert_eq!(close_during(&lab, Action::EndZoom).await, Closing::Now);
    lab.assert_zoom_ended();
}

#[tokio::test(start_paused = true)]
async fn nothing_starts_once_the_app_is_closing() {
    async fn nothing_starts(lab: &Lab) {
        assert!(lab.engine.snapshot().allowed.is_empty());
        assert!(lab.engine.run(Action::Restore).await.is_err());
        assert!(lab.engine.prepare(&["Ana López".into()]).await.is_err());
        assert!(lab.engine.open_projector().await.is_err());
        assert!(lab.engine.save_config(Config::simulated()).await.is_err());
    }

    let lab = Lab::new();
    let (first, second) = (lab.engine.clone(), lab.engine.clone());
    let running = tokio::spawn(async move { first.run(Action::EndZoom).await });
    tokio::time::sleep(Duration::from_millis(60)).await;
    let closing = tokio::spawn(async move { second.request_close().await });
    tokio::time::sleep(Duration::from_millis(10)).await;
    assert!(lab.engine.snapshot().closing);
    nothing_starts(&lab).await;
    assert_eq!(lab.engine.request_close().await, Closing::Stay, "it is already closing");
    assert!(lab.engine.snapshot().closing, "the second time does not wait");
    assert_eq!(lab.engine.answer_close(CloseAnswer::LeaveOpen).await, Ok(false));
    assert!(lab.engine.snapshot().closing);

    assert_eq!(closing.await.unwrap(), Closing::Now);
    running.await.unwrap().unwrap();
    // Until the app really closes.
    nothing_starts(&lab).await;
    assert_eq!(lab.engine.request_close().await, Closing::Now);
}

#[tokio::test(start_paused = true)]
async fn an_action_that_fails_keeps_the_app_open() {
    for (mode, action) in [(Mode::Idle, Action::PutSpeaker), (Mode::SpeakerOnTv, Action::EndZoom)] {
        let lab = Lab::new();
        lab.go_to(mode).await;
        lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
        assert_eq!(close_during(&lab, action).await, Closing::Stay);
        assert!(matches!(lab.state(), AppState::Error { .. }));
        let snapshot = lab.engine.snapshot();
        assert!(!snapshot.close_question && snapshot.allowed.contains(&Action::Restore));
        // Closing again is a decision, and it does not wait for anything.
        assert_eq!(lab.engine.request_close().await, Closing::Ask);
    }
    // Also if it did not even start, or if it was only to open the projector.
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.go_to(Mode::SpeakerOnTv).await;
    assert_eq!(close_during(&lab, Action::ShowImage).await, Closing::Stay);
    assert!(lab.engine.snapshot().allowed.contains(&Action::EndSpeech));

    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    let (opened, closing) = tokio::join!(lab.engine.open_projector(), lab.engine.request_close());
    assert!(opened.is_err());
    assert_eq!(closing, Closing::Stay);
    assert!(lab.engine.snapshot().allowed.contains(&Action::PutSpeaker));
}

#[tokio::test(start_paused = true)]
async fn the_answer_about_the_projector_also_waits() {
    for answer in [CloseAnswer::EndZoom, CloseAnswer::LeaveOpen] {
        for fails in [false, true] {
            let lab = Lab::new();
            assert_eq!(lab.engine.request_close().await, Closing::Ask);
            if fails {
                lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
            }
            // With a shortcut, because the question is over the buttons.
            let (_, leave) = tokio::join!(lab.engine.run(Action::PutSpeaker), lab.engine.answer_close(answer));
            assert_eq!(leave, Ok(!fails), "{answer:?}");
            match (fails, answer) {
                (true, _) => assert!(matches!(lab.state(), AppState::Error { target: Mode::SpeakerOnTv, .. })),
                (false, CloseAnswer::EndZoom) => lab.assert_zoom_ended(),
                (false, _) => assert_eq!(lab.state(), AppState::SpeakerOnTv),
            }
        }
    }
}

#[tokio::test(start_paused = true)]
async fn closing_the_projector_to_leave_says_that_the_app_will_close() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    lab.seen.lock().unwrap().clear();
    assert_eq!(lab.engine.answer_close(CloseAnswer::EndZoom).await, Ok(true));
    let seen = lab.seen.lock().unwrap().clone();
    let running: Vec<_> = seen.iter().filter(|snapshot| snapshot.running.is_some()).collect();
    assert!(!running.is_empty() && running.iter().all(|snapshot| snapshot.closing));
    let last = seen.last().unwrap();
    assert!(last.running.is_none() && last.allowed.is_empty(), "no button between the end and closing");
}

#[tokio::test(start_paused = true)]
async fn the_projector_opened_after_ending_zoom_can_be_closed_to_leave() {
    let lab = Lab::new();
    lab.go_to(Mode::ZoomEnded).await;
    lab.engine.open_projector().await.unwrap();
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    assert_eq!(lab.engine.answer_close(CloseAnswer::EndZoom).await, Ok(true));
    lab.assert_zoom_ended();
}

#[tokio::test(start_paused = true)]
async fn the_app_does_not_close_before_the_notice_about_zoom_can_be_read() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    leave(&lab, &["jose"]);
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
    assert_eq!(lab.engine.answer_close(CloseAnswer::EndZoom).await, Ok(false));
    assert_eq!(lab.state(), AppState::ZoomEnded);
    let snapshot = lab.engine.snapshot();
    assert!(snapshot.zoom_task.unwrap().contains("JOSÉ RAMÍREZ"));
    assert!(snapshot.log[0].text.contains("sigue abierta"), "it says why");
    assert!(snapshot.allowed.contains(&Action::PutSpeaker));
    // It is there to be read, not to keep the app open.
    assert_eq!(lab.engine.request_close().await, Closing::Now);

    // The same if it was closed during the button.
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    leave(&lab, &["jose"]);
    assert_eq!(close_during(&lab, Action::EndAssignment).await, Closing::Stay);
    assert!(lab.engine.snapshot().zoom_task.is_some());
    assert_eq!(lab.engine.request_close().await, Closing::Ask);
}

#[tokio::test(start_paused = true)]
async fn reading_zoom_still_leaves_the_spotlights_by_hand() {
    let lab = Lab::reading_zoom();
    assert!(!lab.engine.snapshot().allowed.contains(&Action::PrepareAssignment));
    lab.go_to(Mode::ImageShown).await;
    assert!(lab.engine.snapshot().zoom_task.unwrap().contains("destaca nuestra cámara"));
    assert!(lab.system.spotlighted().is_empty(), "the app must not spotlight yet");

    let items = lab.check_system().await;
    let zoom: Vec<_> = items
        .iter()
        .filter(|item| {
            ["Reunión de Zoom", "Panel de participantes", "Nuestra cámara en Zoom"].contains(&item.label.as_str())
        })
        .map(|item| (item.label.as_str(), item.status, item.source))
        .collect();
    assert_eq!(
        zoom,
        // Only the real Zoom is read while spotlights are by hand, so that is what the lights say.
        [
            ("Reunión de Zoom", CheckStatus::Ok, Source::Real),
            ("Panel de participantes", CheckStatus::Ok, Source::Real),
            ("Nuestra cámara en Zoom", CheckStatus::Ok, Source::Real),
        ]
    );
    assert!(items.iter().all(|item| item.status == CheckStatus::Ok), "the assignment source is not needed yet");
    assert_eq!(lab.engine.snapshot().health.zoom, Light::Ok);
}

#[tokio::test(start_paused = true)]
async fn a_doubt_about_our_row_stops_before_spotlighting() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    let mut people = lab.system.simulator_state().participants;
    people[0].doubt = Some("Su fila no dice si la cámara está encendida.".into());
    people[0].video_on = false;
    lab.system.set_participants(people);

    let camera = lab.check_system().await.into_iter().find(|item| item.label == "Nuestra cámara en Zoom");
    assert!(camera.is_some_and(|item| item.status == CheckStatus::Problem && item.detail.contains("no dice")));
    lab.run(Action::ShowImage).await;
    let AppState::Error { step, message, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Destacar nuestra cámara en Zoom");
    assert!(message.contains("no dice"), "{message}");
    assert!(lab.system.spotlighted().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_panel_may_be_on_any_screen_away_from_the_tvs_and_the_timer() {
    let lab = Lab::new();
    let place = |screen: u32| Area { x: display(screen).x + 100, y: 100, width: 400, height: 400 };
    for (screen, expected) in [(1, None), (2, None), (3, Some("del timer")), (4, Some("de las teles"))] {
        lab.system.move_panel(place(screen), false);
        let (status, detail) = lab.check(&lab.check_system().await, "Panel de participantes");
        match expected {
            None => assert!(
                status == CheckStatus::Ok && detail.starts_with(&format!("Abierto, en la pantalla {screen}. Lee")),
                "{detail}"
            ),
            Some(what) => assert!(status == CheckStatus::Problem && detail.contains(what), "{detail}"),
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_controls_of_the_timer_may_be_next_to_zoom() {
    let lab = Lab::new();
    let place = Area { x: display(1).x, y: 0, width: 500, height: 1000 };
    lab.system.open_window(floating(30, "Timer (control)", &Config::simulated().timer.program, place));
    let items = lab.check_system().await;
    assert!(items.iter().all(|item| item.status == CheckStatus::Ok), "{items:?}");
    lab.go_to(Mode::AssignmentLive).await;
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
    lab.run(Action::EndZoom).await;
    lab.assert_zoom_ended();
    assert!(lab.system.take_changes().iter().all(|change| !change.displays.contains(&3)));
}

#[tokio::test(start_paused = true)]
async fn the_panel_on_the_tvs_is_not_read() {
    let lab = Lab::new();
    lab.system.move_panel(Area { x: display(4).x + 50, y: 50, width: 400, height: 400 }, false);
    let panel = lab.check_system().await.into_iter().find(|item| item.label == "Panel de participantes");
    assert!(panel.is_some_and(|item| item.status == CheckStatus::Problem));
    lab.engine.prepare(&["Carlos Méndez".into()]).await.unwrap();
    assert!(lab.engine.snapshot().slots.iter().all(|slot| slot.ready().is_none()));
}

#[tokio::test(start_paused = true)]
async fn the_zoom_test_reads_without_touching_zoom() {
    assert!(Lab::new().engine.read_zoom().await.is_err(), "only in the trial app");
    let lab = Lab::reading_zoom();
    let reading = lab.engine.read_zoom().await.unwrap();
    assert!(reading.in_meeting);
    let me: Vec<&str> =
        reading.participants.iter().filter(|person| person.me).map(|person| person.name.as_str()).collect();
    assert_eq!(me, ["Audio y Video (Yo)"]);
    assert!(lab.system.take_changes().is_empty());

    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    assert_eq!(lab.engine.read_zoom().await.unwrap().participants, []);
    assert!(Lab::with_zoom_by_hand().engine.read_zoom().await.is_err());
}

fn people_in_meeting(lab: &Lab) -> Vec<String> {
    lab.system.simulator_state().participants.into_iter().map(|person| person.id).collect()
}

#[tokio::test(start_paused = true)]
async fn the_zoom_test_spotlights_one_person_and_checks_it() {
    use crate::machine::runner::zoom_test::ZoomTest::{AddSpotlight, Check, RemoveSpotlight, Spotlight};
    let lab = Lab::trial();
    let test = |id: &str, test| lab.engine.test_zoom(id.into(), test);
    assert_eq!(test("carlos", Check).await.unwrap(), "No está destacado, según su menú.");
    assert!(lab.system.take_changes().is_empty(), "checking changes nothing");

    test("carlos", Spotlight).await.unwrap();
    test("own", AddSpotlight).await.unwrap();
    assert_eq!(lab.system.spotlighted(), ["carlos", "own"]);
    assert_eq!(test("own", Check).await.unwrap(), "Está destacado, según su menú.");
    test("carlos", RemoveSpotlight).await.unwrap();
    assert_eq!(lab.system.spotlighted(), ["own"]);
    assert_eq!(
        lab.engine.snapshot().log[0].text,
        "Prueba en Zoom: Quitar destacado (carlos). No está destacado, según su menú."
    );

    let error = test("jose", Spotlight).await.unwrap_err();
    assert!(error.contains("cámara apagada"), "{error}");
    assert_eq!(lab.engine.snapshot().log[0].level, LogLevel::Error);
    lab.run(Action::PutSpeaker).await;
    assert!(test("carlos", Check).await.is_err(), "only in the normal state");

    assert!(Lab::new().engine.test_zoom("carlos".into(), Check).await.is_err(), "only in the trial app");
    assert!(Lab::with_zoom_by_hand().engine.test_zoom("carlos".into(), Check).await.is_err());
}

#[tokio::test(start_paused = true)]
async fn nothing_is_done_in_zoom_with_the_panel_on_the_tvs() {
    let lab = Lab::trial();
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.system.move_panel(Area { x: display(4).x + 50, y: 50, width: 400, height: 400 }, false);
    lab.run(Action::ShowImage).await;
    let AppState::Error { step, message, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Destacar nuestra cámara en Zoom");
    assert!(message.contains("teles"), "{message}");
    assert!(lab.system.spotlighted().is_empty());
    assert!(!lab.system.take_changes().iter().any(|change| change.what.contains("spotlight")));
}

#[tokio::test(start_paused = true)]
async fn a_wrong_text_of_zoom_stops_without_spotlighting() {
    let mut config = Config::simulated();
    // Only a part of «Destacar para todos».
    config.zoom.spotlight = "Destacar".into();
    let lab = Lab::with_config(config);
    lab.go_to(Mode::SpeakerOnTv).await;
    lab.run(Action::ShowImage).await;
    let AppState::Error { message, .. } = lab.state() else { panic!("it should stop") };
    assert!(message.contains("Configuración"), "{message}");
    assert!(lab.system.spotlighted().is_empty());
}

#[tokio::test(start_paused = true)]
async fn quitar_written_by_mistake_never_takes_anybody_out() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);
    let mut config = lab.engine.config();
    config.zoom.remove_spotlight = "Quitar".into();
    lab.engine.save_config(config).await.unwrap();
    let everybody = people_in_meeting(&lab);

    lab.run(Action::EndAssignment).await;
    let AppState::Error { step, message, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Quitar los destacados en Zoom");
    assert!(message.contains("parte de"), "{message}");
    assert_eq!(people_in_meeting(&lab), everybody);
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);
}

#[tokio::test(start_paused = true)]
async fn somebody_with_a_doubt_is_never_spotlighted_or_touched() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    let mut people = lab.system.simulator_state().participants;
    let jose = people.iter_mut().find(|person| person.id == "jose").unwrap();
    jose.doubt = Some("Hay otro participante con el mismo nombre.".into());
    lab.system.set_participants(people);
    lab.run(Action::EndAssignment).await;
    let AppState::Error { message, .. } = lab.state() else { panic!("it should stop") };
    assert!(message.contains("no puede usar"), "{message}");
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"], "nothing was removed");
}

#[tokio::test(start_paused = true)]
async fn somebody_out_of_sight_is_not_taken_for_gone() {
    for action in [Action::EndAssignment, Action::EndZoom, Action::Restore] {
        let lab = Lab::new();
        lab.go_to(Mode::AssignmentLive).await;
        // Only our row, the first one, is still in sight, and the list does not move.
        lab.system.set_in_sight(1);
        lab.system.break_wheel();
        lab.run(action).await;
        let AppState::Error { step, message, .. } = lab.state() else { panic!("{action:?} should stop") };
        assert_eq!(step, "Quitar los destacados en Zoom");
        assert!(message.contains("JOSÉ RAMÍREZ") && message.contains("no pudo asegurar"), "{message}");
        assert_eq!(lab.system.spotlighted(), ["jose", "maria"], "still spotlighted, and the app says so");
    }
}

#[tokio::test(start_paused = true)]
async fn somebody_who_left_leaves_a_notice_when_the_whole_list_is_in_sight() {
    for action in [Action::EndAssignment, Action::EndZoom, Action::Restore] {
        let lab = Lab::new();
        lab.go_to(Mode::AssignmentLive).await;
        leave(&lab, &["jose"]);
        lab.run(action).await;
        assert!(matches!(lab.state(), AppState::Idle | AppState::ZoomEnded), "{action:?}: {:?}", lab.state());
        let task = "JOSÉ RAMÍREZ ya no aparece en Zoom con ese nombre. Revisa que no siga destacado.";
        let snapshot = lab.engine.snapshot();
        assert_eq!(snapshot.zoom_task.as_deref(), Some(task), "{action:?}");
        assert_eq!(snapshot.log.iter().filter(|entry| entry.text == task).count(), 1);

        // The next button does not hide it.
        lab.run(Action::PutSpeaker).await;
        assert_eq!(lab.engine.snapshot().zoom_task.as_deref(), Some(task));
        lab.engine.confirm_zoom_task();
        let snapshot = lab.engine.snapshot();
        assert_eq!(snapshot.zoom_task, None);
        assert_eq!(snapshot.log[0].text, format!("Confirmado a mano. {task}"));
    }
}

#[tokio::test(start_paused = true)]
async fn the_notice_names_everybody_who_left() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    leave(&lab, &["jose", "maria"]);
    lab.run(Action::EndAssignment).await;
    let task = lab.engine.snapshot().zoom_task.unwrap();
    assert!(task.starts_with("JOSÉ RAMÍREZ y Hna. María Torres ya no aparecen en Zoom con esos nombres."), "{task}");
}

#[tokio::test(start_paused = true)]
async fn somebody_who_left_is_not_forgotten_if_another_step_fails() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    leave(&lab, &["jose"]);
    // Two changes in OBS and two in Zoom go well.
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 4 }) });
    lab.run(Action::EndZoom).await;
    let AppState::Error { step, .. } = lab.state() else { panic!("it should fail") };
    assert_eq!(step, "Regresar OBS a la escena de la cámara");
    assert!(lab.engine.snapshot().zoom_task.unwrap().contains("JOSÉ RAMÍREZ"));
    lab.run(Action::ConfirmManual).await;
    assert!(lab.engine.snapshot().zoom_task.unwrap().contains("JOSÉ RAMÍREZ"));
}

#[tokio::test(start_paused = true)]
async fn nobody_is_missed_when_everybody_is_there() {
    for action in [Action::EndAssignment, Action::EndZoom, Action::Restore] {
        let lab = Lab::new();
        lab.go_to(Mode::AssignmentLive).await;
        lab.camera("jose", false);
        lab.run(action).await;
        assert!(lab.system.spotlighted().is_empty());
        assert_eq!(lab.engine.snapshot().zoom_task, None, "{action:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn to_end_something_the_tvs_go_first() {
    for action in [Action::EndAssignment, Action::EndZoom, Action::Restore] {
        let lab = Lab::new();
        lab.go_to(Mode::AssignmentLive).await;
        lab.system.set_in_sight(1);
        lab.system.break_wheel();
        lab.run(action).await;
        assert!(matches!(lab.state(), AppState::Error { .. }));
        assert_eq!(lab.on_tv(), SHOWS_JW, "{action:?}: Zoom failed, and the TVs were already fine");
    }
    // Then Zoom, before anything else.
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    lab.run(Action::EndZoom).await;
    let log: Vec<String> = lab.engine.snapshot().log.into_iter().take(5).map(|entry| entry.text).rev().collect();
    assert_eq!(
        log,
        [
            "Mostrar JW Library en las teles",
            "Quitar los destacados en Zoom",
            "Regresar OBS a la escena de la cámara",
            "Cerrar el proyector de OBS",
            "Dejar encima la ventana de JW Library en las teles"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn the_spotlight_is_removed_without_asking_first() {
    let (lab, calls) = watched_lab();
    lab.go_to(Mode::AssignmentLive).await;
    calls.lock().unwrap().clear();
    lab.run(Action::EndAssignment).await;
    assert_eq!(*calls.lock().unwrap(), ["remove jose", "remove maria", "ask jose", "ask maria"]);
}

fn leave(lab: &Lab, ids: &[&str]) {
    let mut people = lab.system.simulator_state().participants;
    people.retain(|person| !ids.contains(&person.id.as_str()));
    lab.system.set_participants(people);
}

async fn wait_seconds(lab: &Lab, seconds: u64) {
    // As the timer of the app does.
    for _ in 0..seconds / 2 {
        tokio::time::sleep(Duration::from_secs(2)).await;
        lab.engine.refresh().await;
    }
}

#[tokio::test(start_paused = true)]
async fn an_assignment_waits_for_somebody_who_cannot_be_seen() {
    let lab = Lab::new();
    lab.camera("jose", true);
    lab.system.set_in_sight(1);
    lab.system.break_wheel();
    lab.engine.prepare(&["José Ramírez".into()]).await.unwrap();
    let snapshot = lab.engine.snapshot();
    assert_eq!(snapshot.slots[0].status, crate::names::SlotStatus::OutOfSight);
    assert!(!snapshot.allowed.contains(&Action::StartAssignment));

    lab.system.set_in_sight(usize::MAX);
    wait_seconds(&lab, 2).await;
    assert!(lab.engine.snapshot().allowed.contains(&Action::StartAssignment));
}

#[tokio::test(start_paused = true)]
async fn a_whole_assignment_with_a_panel_of_two_rows() {
    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.camera("jose", true);
    lab.engine.prepare(&["José Ramírez".into(), "María Torres".into()]).await.unwrap();
    let seen = lab.seen.lock().unwrap().clone();
    let searching = |snapshot: &Snapshot| {
        snapshot.slots.iter().filter(|slot| slot.status == crate::names::SlotStatus::Searching).count()
    };
    assert_eq!(seen.iter().map(searching).max(), Some(2), "it does not say that they are not there yet");
    let slots = lab.engine.snapshot().slots;
    assert!(slots[0].ready().is_some());
    assert!(matches!(slots[1].status, crate::names::SlotStatus::CameraOff { .. }));

    // The list goes to where the person is, and there it sees the camera.
    wait_seconds(&lab, 10).await;
    assert!(lab.system.first_row() > 0);
    lab.camera("maria", true);
    wait_seconds(&lab, 10).await;
    assert!(lab.engine.snapshot().allowed.contains(&Action::StartAssignment));

    lab.run(Action::StartAssignment).await;
    assert_eq!(lab.state(), Mode::AssignmentLive.into());
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn somebody_who_joins_later_is_found_out_of_sight() {
    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.engine.prepare(&["Pedro Salas".into()]).await.unwrap();
    assert_eq!(lab.engine.snapshot().slots[0].status, crate::names::SlotStatus::NotFound);
    let mut people = lab.system.simulator_state().participants;
    let pedro = Participant { id: "pedro".into(), name: "Pedro Salas".into(), ..people[1].clone() };
    people.push(pedro);
    lab.system.set_participants(people);
    wait_seconds(&lab, 2).await;
    assert_eq!(lab.engine.snapshot().slots[0].status, crate::names::SlotStatus::OutOfSight, "not looked for yet");
    wait_seconds(&lab, 14).await;
    assert!(lab.engine.snapshot().slots[0].ready().is_some());
}

#[tokio::test(start_paused = true)]
async fn somebody_who_joins_after_others_left_is_not_said_to_be_missing() {
    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.engine.prepare(&["Pedro Salas".into()]).await.unwrap();
    let mut people = lab.system.simulator_state().participants;
    let pedro = Participant { id: "pedro".into(), name: "Pedro Salas".into(), ..people[1].clone() };
    // Somebody leaves, and the title says one less.
    people.remove(3);
    lab.system.set_participants(people.clone());
    wait_seconds(&lab, 4).await;
    // With the new one it says the same as at the beginning.
    people.push(pedro);
    lab.system.set_participants(people);
    wait_seconds(&lab, 4).await;
    assert_eq!(lab.engine.snapshot().slots[0].status, crate::names::SlotStatus::OutOfSight, "not looked for yet");
    wait_seconds(&lab, 14).await;
    assert!(lab.engine.snapshot().slots[0].ready().is_some());
}

#[tokio::test(start_paused = true)]
async fn somebody_who_leaves_out_of_sight_stops_being_ready() {
    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.camera("maria", true);
    lab.engine.prepare(&["María Torres".into()]).await.unwrap();
    assert!(lab.engine.snapshot().slots[0].ready().is_some());
    let mut people = lab.system.simulator_state().participants;
    people.retain(|person| person.id != "maria");
    lab.system.set_participants(people);
    wait_seconds(&lab, 26).await;
    assert_eq!(lab.engine.snapshot().slots[0].status, crate::names::SlotStatus::NotFound);
}

#[tokio::test(start_paused = true)]
async fn a_button_stops_the_search_in_the_list() {
    let lab = Lab::new();
    lab.system.set_in_sight(1);
    let engine = lab.engine.clone();
    let preparing = tokio::spawn(async move { engine.prepare(&["María Torres".into()]).await });
    tokio::time::sleep(Duration::from_millis(60)).await;
    assert_eq!(lab.engine.snapshot().slots[0].status, crate::names::SlotStatus::Searching);
    lab.run(Action::CancelAssignment).await;
    let row = lab.system.first_row();
    assert!(row > 0, "it was moving the list");
    preparing.await.unwrap().unwrap();
    assert_eq!(lab.system.first_row(), row, "and it went no further");
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn the_zoom_test_goes_through_the_whole_list() {
    let lab = Lab::trial();
    lab.system.set_in_sight(2);
    let reading = lab.engine.read_zoom().await.unwrap();
    assert_eq!((reading.participants.len(), reading.total, reading.complete), (6, Some(6), true));
    lab.system.break_wheel();
    let reading = lab.engine.read_zoom().await.unwrap();
    assert!(!reading.complete);
}

#[tokio::test(start_paused = true)]
async fn the_number_of_participants_is_not_saved_in_the_title_of_the_panel() {
    let lab = Lab::new();
    let mut config = lab.engine.config();
    config.windows.zoom_participants.title = "Participantes (52)".into();
    lab.engine.save_config(config).await.unwrap();
    assert_eq!(lab.engine.config().windows.zoom_participants.title, "Participantes");
}

#[tokio::test(start_paused = true)]
async fn our_spotlight_replaces_the_one_of_the_speaker() {
    let lab = Lab::trial();
    lab.engine.test_zoom("carlos".into(), crate::machine::runner::zoom_test::ZoomTest::Spotlight).await.unwrap();
    lab.go_to(Mode::ImageShown).await;
    assert_eq!(lab.system.spotlighted(), ["own"], "«Reemplazar destacado»");
    let items = lab.check_system().await;
    assert_eq!(
        lab.check(&items, "Menú de Zoom"),
        (CheckStatus::Ok, "Se abre y se cierra. Nuestra cámara está destacada".into())
    );
    lab.run(Action::HideImage).await;
    assert!(lab.system.spotlighted().is_empty());
}

#[tokio::test(start_paused = true)]
async fn after_closing_halfway_the_app_remembers_what_was_going_on() {
    for mode in [Mode::SpeakerOnTv, Mode::ImageShown, Mode::AssignmentLive] {
        for action in [Action::Restore, Action::EndZoom] {
            let lab = Lab::new();
            lab.go_to(mode).await;
            let (on_tv, spotlighted) = (lab.on_tv(), lab.system.spotlighted());

            let lab = lab.reopen();
            let session = lab.interrupted();
            assert_eq!(session.during, mode);
            let names: Vec<&str> = session.people.iter().map(|person| person.name.as_str()).collect();
            let expected: &[&str] =
                if mode == Mode::AssignmentLive { &["JOSÉ RAMÍREZ", "Hna. María Torres"] } else { &[] };
            assert_eq!(names, expected);
            assert_eq!(lab.engine.snapshot().allowed, [Action::Restore, Action::EndZoom, Action::ConfirmNormal]);

            // Nothing changes until somebody presses a button.
            for _ in 0..3 {
                lab.engine.refresh().await;
            }
            assert_eq!((lab.on_tv(), lab.system.spotlighted()), (on_tv, spotlighted));

            lab.run(action).await;
            match action {
                Action::Restore => lab.assert_normal(),
                _ => lab.assert_zoom_ended(),
            }
            assert_eq!(lab.reopen().state(), AppState::Idle, "it is over");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn closing_in_the_middle_of_a_sequence_is_remembered() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentPreparing).await;
    let engine = lab.engine.clone();
    let sequence = tokio::spawn(async move { engine.run(Action::StartAssignment).await });
    while lab.system.spotlighted().is_empty() {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    sequence.abort();
    assert_eq!(lab.system.spotlighted(), ["jose"]);

    let lab = lab.reopen();
    assert_eq!(lab.interrupted().during, Mode::AssignmentLive);
    lab.run(Action::Restore).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn a_failed_step_is_also_remembered() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    let fail = || SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) };
    lab.system.simulate(fail());
    lab.run(Action::EndAssignment).await;
    assert!(matches!(lab.state(), AppState::Error { target: Mode::Idle, .. }));

    // It was being ended, so it is still going on, also after a second failure.
    for _ in 0..2 {
        let lab = lab.reopen();
        assert_eq!((lab.interrupted().during, lab.interrupted().people.len()), (Mode::AssignmentLive, 2));
        lab.system.simulate(fail());
        lab.run(Action::Restore).await;
        assert!(matches!(lab.state(), AppState::Error { target: Mode::Idle, .. }));
    }
    let lab = lab.reopen();
    lab.run(Action::Restore).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn with_nothing_going_on_there_is_nothing_to_remember() {
    for mode in [Mode::Idle, Mode::AssignmentPreparing, Mode::ZoomEnded] {
        let lab = Lab::new();
        lab.go_to(mode).await;
        assert!(!lab.session_file().exists(), "{mode:?}");
        assert_eq!(lab.reopen().state(), AppState::Idle, "{mode:?}");
    }
    for (mode, action) in [(Mode::SpeakerOnTv, Action::EndSpeech), (Mode::AssignmentLive, Action::EndAssignment)] {
        let lab = Lab::new();
        lab.go_to(mode).await;
        assert!(lab.session_file().exists(), "{mode:?}");
        lab.run(action).await;
        assert!(!lab.session_file().exists(), "{mode:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_volunteer_can_say_that_everything_is_normal() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    let lab = lab.reopen();
    lab.run(Action::ConfirmNormal).await;
    assert_eq!(lab.state(), AppState::Idle);
    assert!(lab.system.take_changes().is_empty());
    assert_eq!(lab.reopen().state(), AppState::Idle);
}

#[tokio::test(start_paused = true)]
async fn leaving_the_projector_open_is_remembered() {
    use super::CloseAnswer;

    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    assert_eq!(lab.engine.answer_close(CloseAnswer::LeaveOpen).await, Ok(true));
    assert_eq!(lab.reopen().interrupted().during, Mode::AssignmentLive);
}

#[tokio::test(start_paused = true)]
async fn without_the_names_the_volunteer_looks_at_zoom() {
    let lab = Lab::new();
    lab.go_to(Mode::AssignmentLive).await;
    std::fs::write(lab.session_file(), "{").unwrap();
    assert_eq!(lab.reopen().state(), AppState::Interrupted { session: None });

    // Closing halfway again must not replace it with a file that says that nobody was spotlighted.
    let again = lab.reopen();
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    again.run(Action::Restore).await;
    assert!(matches!(again.state(), AppState::Error { .. }));
    lab.system.simulate(SimulatorChange::Fault { fault: None });

    let lab = lab.reopen();
    assert_eq!(lab.state(), AppState::Interrupted { session: None });
    assert_eq!(lab.engine.snapshot().zoom_task, None, "the assignment may still be going on");
    lab.run(Action::Restore).await;
    assert_eq!(lab.state(), AppState::Idle);
    assert!(lab.engine.snapshot().zoom_task.unwrap().contains("destacado"));
    assert_eq!(lab.reopen().state(), AppState::Idle);
}

#[tokio::test(start_paused = true)]
async fn a_file_that_cannot_be_written_stops_nothing() {
    let lab = Lab::new();
    // A folder where the temporary file goes.
    let blocked = lab.dir.join("session.json.tmp");
    std::fs::create_dir(&blocked).unwrap();
    lab.run(Action::PutSpeaker).await;
    lab.run(Action::ShowImage).await;
    assert_eq!(lab.state(), AppState::ImageShown);
    assert!(lab.engine.snapshot().session_problem.unwrap().contains("No se pudo guardar"));
    assert_eq!(errors(&lab), 1, "noted only once");

    std::fs::remove_dir(&blocked).unwrap();
    lab.run(Action::HideImage).await;
    assert_eq!(lab.engine.snapshot().session_problem, None);
}

#[tokio::test(start_paused = true)]
async fn an_update_waits_until_what_was_left_halfway_is_solved() {
    let lab = Lab::new();
    lab.go_to(Mode::SpeakerOnTv).await;
    let lab = lab.reopen();
    lab.engine.check_for_update().await;
    assert!(lab.engine.install_update().await.is_err());
    lab.run(Action::Restore).await;
    assert_eq!(offer(&lab).blocked, None);
}

/// Shown in the modes where the TVs are watched.
const WATCHED: [Mode; 3] = [Mode::SpeakerOnTv, Mode::ImageShown, Mode::AssignmentLive];

async fn lab_in(mode: Mode) -> Lab {
    let lab = Lab::new();
    lab.go_to(mode).await;
    lab
}

/// The warning appears after two looks, nothing is touched, and it goes away by itself.
async fn assert_warns(mode: Mode, wrong: impl AsyncFn(&Lab), solve: impl AsyncFn(&Lab), expected: &str) {
    let lab = lab_in(mode).await;
    wait_seconds(&lab, 6).await;
    assert_eq!((tv_problem(&lab), errors(&lab)), (None, 0), "{mode:?} {expected}");
    wrong(&lab).await;
    lab.system.take_changes();
    lab.engine.refresh().await;
    assert_eq!(tv_problem(&lab), None, "{mode:?} {expected}: one look is not enough");
    wait_seconds(&lab, 20).await;
    let text = tv_problem(&lab).unwrap_or_else(|| panic!("{mode:?} {expected}"));
    assert!(text.contains(expected), "{mode:?} {expected}: {text}");
    let logged = lab.engine.snapshot().log.iter().filter(|entry| entry.text == text).count();
    assert_eq!(logged, 1, "{mode:?} {expected}: once in the log");
    assert_eq!(lab.state(), mode.into());
    assert!(lab.system.take_changes().is_empty(), "{mode:?} {expected}: it only warns");

    solve(&lab).await;
    lab.engine.refresh().await;
    assert_eq!(tv_problem(&lab), None, "{mode:?} {expected}");
    assert_eq!(lab.engine.snapshot().log[0].text, "Se resolvió el problema con las teles");
    assert_eq!(lab.seen.lock().unwrap().last().unwrap().tv_problem, None, "the interface knows");
}

fn simulate(change: SimulatorChange) -> impl AsyncFn(&Lab) {
    async move |lab: &Lab| lab.system.simulate(change.clone())
}

#[tokio::test(start_paused = true)]
async fn a_projector_that_closes_is_noticed() {
    for (mode, what) in WATCHED.into_iter().zip(["al discursante", "la imagen", "la asignación"]) {
        let closed = simulate(SimulatorChange::ProjectorOpen { on: false });
        assert_warns(mode, closed, simulate(SimulatorChange::ProjectorOpen { on: true }), what).await;
    }
}

#[tokio::test(start_paused = true)]
async fn the_button_of_the_warning_opens_the_projector() {
    let lab = lab_in(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    wait_seconds(&lab, 4).await;
    assert!(lab.engine.snapshot().tv_problem.unwrap().can_open_projector);
    lab.engine.open_projector().await.unwrap();
    assert_eq!(tv_problem(&lab), None, "without waiting for the next look");
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SHOWS_SPEAKER));
}

#[tokio::test(start_paused = true)]
async fn the_button_is_offered_only_when_it_would_work() {
    let offered = async |lab: &Lab, expected: &str| {
        wait_seconds(lab, 4).await;
        let problem = lab.engine.snapshot().tv_problem.unwrap();
        assert!(problem.text.contains(expected), "{expected}: {}", problem.text);
        problem.can_open_projector
    };
    // OBS closed whole, and opened again without its projector.
    let lab = lab_in(Mode::SpeakerOnTv).await;
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    assert!(!offered(&lab, "Abre OBS").await);
    lab.system.simulate(SimulatorChange::ObsConnected { on: true });
    assert!(offered(&lab, "se cerró").await);

    lab.system.open_window(projector(20, 2));
    assert!(!offered(&lab, "pantalla 2").await);

    let lab = lab_in(Mode::SpeakerOnTv).await;
    lab.system.open_window(projector(20, 4));
    assert!(!offered(&lab, "2 proyectores").await);
}

#[tokio::test(start_paused = true)]
async fn another_source_on_the_tvs_is_noticed() {
    let sources = Config::simulated().obs.sources;
    let scene = Config::simulated().obs.projector_scene;
    for (mode, own) in WATCHED.into_iter().zip([TvSource::Speaker, TvSource::JwLibrary, TvSource::Assignment]) {
        let show = |shown: bool| {
            let (scene, own) = (scene.clone(), sources.get(own).to_string());
            async move |lab: &Lab| lab.system.show_source(&scene, &own, shown).await.unwrap()
        };
        assert_warns(mode, show(false), show(true), "otra cosa").await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_window_that_closes_later_is_noticed() {
    for (edit, expected) in SECOND_PROBLEMS {
        let lab = lab_in(Mode::SpeakerOnTv).await;
        edit(&lab.system);
        wait_seconds(&lab, 6).await;
        assert!(tv_problem(&lab).is_some(), "{expected}");
    }
    // Opened again it gets its title back before anybody has to know.
    let lab = lab_in(Mode::SpeakerOnTv).await;
    reopen_second(&lab.system);
    wait_seconds(&lab, 6).await;
    assert_eq!(tv_problem(&lab), None);
    let minimize = |on: bool| async move |lab: &Lab| lab.system.minimize(SIMULATED_JW_MEDIA_TITLE, on);
    assert_warns(Mode::ImageShown, minimize(true), minimize(false), "sin minimizar").await;
    let minimize = |on: bool| async move |lab: &Lab| lab.system.minimize(ZOOM, on);
    assert_warns(Mode::AssignmentLive, minimize(true), minimize(false), "minimizada").await;
}

#[tokio::test(start_paused = true)]
async fn a_scene_that_changes_takes_the_image_away_from_zoom() {
    let choose = |scene: &'static str| async move |lab: &Lab| lab.system.set_scene(scene).await.unwrap();
    assert_warns(Mode::ImageShown, choose("Lector"), choose(SIMULATED_IMAGE_SCENE), "ya no ven la imagen").await;

    // Without an image the scene is up to the volunteer.
    let lab = lab_in(Mode::SpeakerOnTv).await;
    choose("Lector")(&lab).await;
    wait_seconds(&lab, 6).await;
    assert_eq!(tv_problem(&lab), None);
}

#[tokio::test(start_paused = true)]
async fn not_being_able_to_look_is_not_a_closed_projector() {
    let obs = |on: bool| simulate(SimulatorChange::ObsConnected { on });
    assert_warns(Mode::SpeakerOnTv, obs(false), obs(true), "No se pudo comprobar").await;
}

#[tokio::test(start_paused = true)]
async fn a_moment_without_projector_warns_nobody() {
    let lab = lab_in(Mode::SpeakerOnTv).await;
    for _ in 0..3 {
        lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
        // Two looks at the same time are still one.
        tokio::join!(lab.engine.refresh(), lab.engine.refresh());
        lab.system.simulate(SimulatorChange::ProjectorOpen { on: true });
        wait_seconds(&lab, 2).await;
    }
    assert_eq!((tv_problem(&lab), errors(&lab)), (None, 0));
}

#[tokio::test(start_paused = true)]
async fn with_the_usual_on_the_tvs_nobody_watches_them() {
    for mode in [Mode::Idle, Mode::AssignmentPreparing, Mode::ZoomEnded] {
        let lab = lab_in(mode).await;
        lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
        wait_seconds(&lab, 6).await;
        assert_eq!(tv_problem(&lab), None, "{mode:?}");
    }
    // Stopped halfway, or closed: there the app already says what to do.
    let lab = lab_in(Mode::SpeakerOnTv).await;
    let reopened = lab.reopen();
    reopened.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    wait_seconds(&reopened, 6).await;
    assert!(matches!(reopened.state(), AppState::Interrupted { .. }));
    assert_eq!(tv_problem(&reopened), None);
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    lab.run(Action::ShowImage).await;
    assert!(matches!(lab.state(), AppState::Error { .. }));
    wait_seconds(&lab, 6).await;
    assert_eq!(tv_problem(&lab), None);
}

/// So there is time for something else during a look.
struct SlowDisplays(Arc<dyn Displays>);

#[async_trait::async_trait]
impl Displays for SlowDisplays {
    async fn list(&self) -> Result<Vec<Display>, crate::platform::PlatformError> {
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.0.list().await
    }
}

#[tokio::test(start_paused = true)]
async fn what_was_seen_before_a_button_is_not_used_after_it() {
    // Whenever the button comes during the look.
    for moment in (0..200).step_by(10) {
        let lab = Lab::with_platform(Config::simulated(), |platform| {
            let displays = Arc::new(SlowDisplays(platform.displays.clone()));
            Platform { displays, ..platform }
        });
        lab.go_to(Mode::SpeakerOnTv).await;
        lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
        wait_seconds(&lab, 2).await;
        tokio::time::sleep(Duration::from_secs(2)).await;
        let engine = lab.engine.clone();
        let look = tokio::spawn(async move { engine.watch_tvs().await });
        tokio::time::sleep(Duration::from_millis(moment)).await;
        let warned = errors(&lab);
        lab.engine.open_projector().await.unwrap();
        look.await.unwrap();
        assert_eq!((tv_problem(&lab), errors(&lab)), (None, warned), "{moment}");
    }
}

fn status(lab: &Lab, slot: usize) -> crate::names::SlotStatus {
    lab.engine.snapshot().slots[slot].status.clone()
}

fn is_ready(lab: &Lab, slot: usize) -> bool {
    lab.engine.snapshot().slots[slot].ready().is_some()
}

fn present(lab: &Lab, id: &str, on: bool) {
    lab.system.simulate(SimulatorChange::Present { id: id.into(), on });
}

#[tokio::test(start_paused = true)]
async fn somebody_of_the_assignment_who_leaves_or_turns_the_camera_off_is_noticed() {
    use crate::names::SlotStatus;

    let lab = lab_in(Mode::AssignmentLive).await;
    wait_seconds(&lab, 2).await;
    lab.camera("jose", false);
    wait_seconds(&lab, 16).await;
    assert!(matches!(status(&lab, 0), SlotStatus::CameraOff { .. }));
    assert!(is_ready(&lab, 1));
    assert!(lab.engine.snapshot().log[0].text.contains("RAMÍREZ apagó la cámara"));
    wait_seconds(&lab, 30).await;
    assert_eq!(errors(&lab), 1, "once in the log");

    lab.camera("jose", true);
    present(&lab, "maria", false);
    wait_seconds(&lab, 16).await;
    assert!(is_ready(&lab, 0));
    assert_eq!(status(&lab, 1), SlotStatus::NotFound);
    assert_eq!(lab.engine.snapshot().slots[1].name, "Hna. María Torres");
    // Nothing changes by itself, and it ends as always.
    assert_eq!((lab.state(), tv_problem(&lab)), (AppState::AssignmentLive, None));
    assert_eq!(lab.on_tv(), SHOWS_ASSIGNMENT);

    present(&lab, "maria", true);
    wait_seconds(&lab, 16).await;
    assert!(is_ready(&lab, 1));
    present(&lab, "maria", false);
    wait_seconds(&lab, 16).await;
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn a_similar_name_does_not_take_the_place_of_who_left() {
    let lab = lab_in(Mode::AssignmentLive).await;
    let mut people = lab.system.simulator_state().participants;
    for person in &mut people {
        if person.id == "jose" {
            (person.id, person.name) = ("other".into(), "José Ramírez Díaz".into());
        }
    }
    lab.system.set_participants(people);
    wait_seconds(&lab, 16).await;
    assert_eq!(status(&lab, 0), crate::names::SlotStatus::NotFound);
}

#[tokio::test(start_paused = true)]
async fn who_is_not_in_a_list_seen_by_halves_has_not_left() {
    let lab = lab_in(Mode::AssignmentLive).await;
    lab.system.break_wheel();
    lab.system.set_in_sight(1);
    wait_seconds(&lab, 16).await;
    assert_eq!(status(&lab, 0), crate::names::SlotStatus::OutOfSight);
    assert_eq!(errors(&lab), 0, "nobody left");
}

#[tokio::test(start_paused = true)]
async fn without_the_panel_the_last_known_stays_with_the_reason() {
    let lab = lab_in(Mode::AssignmentLive).await;
    lab.camera("jose", false);
    wait_seconds(&lab, 16).await;
    let known = lab.engine.snapshot().slots;
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    wait_seconds(&lab, 40).await;
    let snapshot = lab.engine.snapshot();
    assert_eq!(snapshot.slots, known);
    assert!(snapshot.people_problem.is_some());
    assert_eq!(errors(&lab), 2, "once in the log");

    lab.system.simulate(SimulatorChange::InMeeting { on: true });
    wait_seconds(&lab, 16).await;
    assert_eq!(lab.engine.snapshot().people_problem, None);
}

#[tokio::test(start_paused = true)]
async fn in_a_big_meeting_the_list_goes_to_each_person() {
    use crate::names::SlotStatus;

    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.go_to(Mode::AssignmentLive).await;
    wait_seconds(&lab, 4).await;
    lab.camera("maria", false);
    wait_seconds(&lab, 44).await;
    assert!(is_ready(&lab, 0));
    assert!(matches!(status(&lab, 1), SlotStatus::CameraOff { .. }));
    present(&lab, "jose", false);
    wait_seconds(&lab, 60).await;
    assert_eq!(status(&lab, 0), SlotStatus::NotFound);
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
}

#[tokio::test(start_paused = true)]
async fn a_button_does_not_wait_for_the_list_of_a_live_assignment() {
    let lab = Lab::new();
    lab.system.set_in_sight(1);
    lab.go_to(Mode::AssignmentLive).await;
    let engine = lab.engine.clone();
    let looking = tokio::spawn(async move {
        loop {
            engine.watch_people().await;
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    });
    // Until the list is moving.
    let row = lab.system.first_row();
    while lab.system.first_row() == row {
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
    assert!(!looking.is_finished());
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn the_tvs_are_watched_while_the_list_moves() {
    let lab = lab_in(Mode::AssignmentLive).await;
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    // Reading the list never ends.
    let _reading = lab.engine.roster.lock().await;
    let _ = tokio::time::timeout(Duration::from_secs(6), lab.engine.refresh()).await;
    assert!(tv_problem(&lab).unwrap().contains("la asignación"));
}

#[tokio::test(start_paused = true)]
async fn nobody_takes_the_place_of_the_chosen_person() {
    use crate::names::SlotStatus;

    let lab = Lab::new();
    for id in ["ana", "ana2"] {
        lab.camera(id, true);
    }
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    assert!(lab.engine.choose(0, "nobody".into()).await.is_err());
    lab.engine.choose(0, "ana2".into()).await.unwrap();
    assert!(is_ready(&lab, 0));

    present(&lab, "ana2", false);
    wait_seconds(&lab, 2).await;
    let SlotStatus::ChosenGone { participant, candidates } = status(&lab, 0) else { panic!("{:?}", status(&lab, 0)) };
    assert_eq!(participant.name, "Ana López García");
    assert_eq!(candidates.iter().map(|person| person.id.as_str()).collect::<Vec<_>>(), ["ana"]);
    assert!(lab.engine.run(Action::StartAssignment).await.is_err());

    present(&lab, "ana2", true);
    lab.camera("ana2", true);
    wait_seconds(&lab, 2).await;
    assert_eq!(lab.engine.snapshot().slots[0].ready().unwrap().id, "ana2", "back by themselves");

    present(&lab, "ana2", false);
    wait_seconds(&lab, 2).await;
    lab.engine.choose(0, "ana".into()).await.unwrap();
    assert_eq!(lab.engine.snapshot().slots[0].ready().unwrap().id, "ana");
}

#[tokio::test(start_paused = true)]
async fn the_chosen_person_is_looked_for_in_the_whole_list() {
    use crate::names::SlotStatus;

    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.camera("ana2", true);
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    lab.engine.choose(0, "ana2".into()).await.unwrap();
    present(&lab, "ana2", false);
    wait_seconds(&lab, 26).await;
    assert!(matches!(status(&lab, 0), SlotStatus::ChosenGone { .. }), "{:?}", status(&lab, 0));
    present(&lab, "ana2", true);
    wait_seconds(&lab, 2).await;
    assert_eq!(status(&lab, 0), SlotStatus::OutOfSight, "somebody joined and was not seen");
    wait_seconds(&lab, 30).await;
    assert!(is_ready(&lab, 0));
}

#[tokio::test(start_paused = true)]
async fn while_preparing_the_last_known_stays_when_zoom_cannot_be_read() {
    let lab = lab_in(Mode::AssignmentPreparing).await;
    let known = lab.engine.snapshot().slots;
    let can_start = || lab.engine.snapshot().allowed.contains(&Action::StartAssignment);
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    wait_seconds(&lab, 2).await;
    let snapshot = lab.engine.snapshot();
    assert_eq!(snapshot.slots, known);
    assert!(snapshot.people_problem.is_some(), "the reason is there from the first time");
    assert!(can_start(), "one may be a bad moment");
    wait_seconds(&lab, 2).await;
    assert!(!can_start());
    assert!(lab.engine.run(Action::StartAssignment).await.is_err());
    wait_seconds(&lab, 10).await;
    assert_eq!(lab.engine.snapshot().slots, known);
    assert_eq!(errors(&lab), 1, "once in the log");

    lab.system.simulate(SimulatorChange::InMeeting { on: true });
    wait_seconds(&lab, 2).await;
    assert!(can_start());
    assert_eq!(lab.engine.snapshot().people_problem, None);
    // They have to be in a row.
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    wait_seconds(&lab, 2).await;
    assert!(can_start());
}

#[tokio::test(start_paused = true)]
async fn preparing_without_zoom_says_why_and_not_that_nobody_is_there() {
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    lab.engine.prepare(&["José Ramírez".into()]).await.unwrap();
    assert_eq!(status(&lab, 0), crate::names::SlotStatus::Searching);
    assert!(lab.engine.snapshot().people_problem.is_some());
    lab.run(Action::CancelAssignment).await;
    assert_eq!(lab.engine.snapshot().people_problem, None);
}

/// Reading the panel takes a while, and it counts the times.
struct SlowZoom {
    zoom: Arc<dyn crate::platform::ZoomController>,
    took: Duration,
    reads: Arc<std::sync::atomic::AtomicUsize>,
    /// What was asked or removed, and whose.
    calls: Arc<Mutex<Vec<String>>>,
    /// What takes to close the menu that was open.
    closing: Duration,
    /// What takes to say whether somebody is spotlighted.
    answer: Duration,
    /// How many times it says that Maria is not spotlighted yet.
    late: Mutex<u32>,
}

impl SlowZoom {
    fn new(platform: &Platform) -> Self {
        Self {
            zoom: platform.zoom.clone().unwrap(),
            took: Duration::ZERO,
            reads: Arc::default(),
            calls: Arc::default(),
            closing: Duration::ZERO,
            answer: Duration::ZERO,
            late: Default::default(),
        }
    }
}

type Answer<T> = Result<T, crate::platform::PlatformError>;

#[async_trait::async_trait]
impl crate::platform::ZoomController for SlowZoom {
    async fn in_meeting(&self, config: &Config) -> Answer<bool> {
        self.zoom.in_meeting(config).await
    }
    async fn participants(&self, config: &Config) -> Answer<ParticipantList> {
        self.reads.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        tokio::time::sleep(self.took).await;
        self.zoom.participants(config).await
    }
    async fn search(&self, config: &Config, wanted: &crate::platform::zoom_search::Wanted) -> Answer<ParticipantList> {
        self.zoom.search(config, wanted).await
    }
    async fn spotlighted(&self, config: &Config, id: &str) -> Answer<bool> {
        self.calls.lock().unwrap().push(format!("ask {id}"));
        tokio::time::sleep(self.answer).await;
        if id == "maria" {
            let mut late = self.late.lock().unwrap();
            if *late > 0 {
                *late -= 1;
                return Ok(false);
            }
        }
        self.zoom.spotlighted(config, id).await
    }
    async fn spotlight(&self, config: &Config, id: &str) -> Answer<()> {
        self.zoom.spotlight(config, id).await
    }
    async fn add_spotlight(&self, config: &Config, id: &str) -> Answer<()> {
        self.zoom.add_spotlight(config, id).await
    }
    async fn remove_spotlight(&self, config: &Config, id: &str) -> Answer<()> {
        self.calls.lock().unwrap().push(format!("remove {id}"));
        self.zoom.remove_spotlight(config, id).await
    }
    async fn settle(&self) {
        tokio::time::sleep(self.closing).await;
        self.calls.lock().unwrap().push("settled".into());
    }
}

/// A lab where reading the panel takes `took`, and how many times it was read.
fn slow_lab(took: Duration) -> (Lab, impl Fn() -> usize) {
    let reads = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = reads.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| {
        let slow = SlowZoom { took, reads: counter, ..SlowZoom::new(&platform) };
        Platform { zoom: Some(Arc::new(slow)), ..platform }
    });
    (lab, move || reads.load(std::sync::atomic::Ordering::Relaxed))
}

/// A lab that keeps the menus that are opened to look for a spotlight or to remove it.
fn watched_lab() -> (Lab, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::<Mutex<Vec<String>>>::default();
    let kept = calls.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| {
        let watched = SlowZoom { calls: kept, ..SlowZoom::new(&platform) };
        Platform { zoom: Some(Arc::new(watched)), ..platform }
    });
    (lab, calls)
}

/// Starts an assignment of two with a Zoom that takes `answer` seconds to say who is spotlighted. Who it
/// was asked about.
async fn start_with_slow_zoom(answer: u64, late: u32) -> (Lab, Vec<String>) {
    let calls = Arc::<Mutex<Vec<String>>>::default();
    let kept = calls.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| {
        let answer = Duration::from_secs(answer);
        let slow = SlowZoom { calls: kept, answer, late: late.into(), ..SlowZoom::new(&platform) };
        Platform { zoom: Some(Arc::new(slow)), ..platform }
    });
    lab.go_to(Mode::AssignmentPreparing).await;
    calls.lock().unwrap().clear();
    lab.system.take_changes();
    lab.run(Action::StartAssignment).await;
    let asked = calls.lock().unwrap().iter().filter(|call| call.starts_with("ask")).cloned().collect();
    (lab, asked)
}

#[tokio::test(start_paused = true)]
async fn a_slow_zoom_is_looked_at_more_than_once_for_the_second_person() {
    // Each answer takes longer than the time to verify (3 s).
    let (lab, asked) = start_with_slow_zoom(4, 2).await;
    assert_eq!(lab.state(), AppState::AssignmentLive);
    assert_eq!(
        asked,
        ["ask jose", "ask maria", "ask maria", "ask maria", "ask jose"],
        "the first one is only asked again at the end"
    );
    let added = lab.system.take_changes().iter().filter(|change| change.what == "add_spotlight").count();
    assert_eq!(added, 1, "looking again is not trying again");
}

#[tokio::test(start_paused = true)]
async fn a_second_spotlight_that_never_shows_stops_after_three_looks() {
    let (lab, asked) = start_with_slow_zoom(4, u32::MAX).await;
    let AppState::Error { step, .. } = lab.state() else { panic!("it should stop") };
    assert_eq!(step, "Destacar en Zoom a Hna. María Torres");
    assert_eq!(asked, ["ask jose", "ask maria", "ask maria", "ask maria"]);
}

#[tokio::test(start_paused = true)]
async fn the_looks_that_are_missing_do_not_wait_forever() {
    // One answer spends almost all the time of a look (40 s).
    let (lab, asked) = start_with_slow_zoom(39, u32::MAX).await;
    assert!(matches!(lab.state(), AppState::Error { .. }));
    assert_eq!(asked, ["ask jose", "ask maria", "ask maria"]);
}

#[tokio::test(start_paused = true)]
async fn zoom_rests_between_two_readings_while_preparing() {
    // What a reading takes, and until when there is not another one.
    for (took, rest) in [(100, 2000), (1000, 4000), (3000, 12_000), (4500, 15_000)] {
        let (lab, reads) = slow_lab(Duration::from_millis(took));
        lab.engine.prepare(&["Ana López".into()]).await.unwrap();
        let read = Instant::now();
        assert_eq!(reads(), 1);
        while reads() == 1 {
            tokio::time::sleep(Duration::from_millis(50)).await;
            lab.engine.refresh_slots().await;
        }
        let rested = read.elapsed() - Duration::from_millis(took);
        let rest = Duration::from_millis(rest);
        assert!(
            rested >= rest - Duration::from_millis(100) && rested <= rest + Duration::from_millis(100),
            "{rested:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn moving_the_list_does_not_count_for_the_rest() {
    let lab = Lab::new();
    lab.system.set_in_sight(1);
    let start = Instant::now();
    lab.engine.prepare(&["María Torres".into()]).await.unwrap();
    assert!(start.elapsed() > Duration::from_millis(600), "the list moved");
    lab.camera("maria", true);
    lab.system.set_in_sight(usize::MAX);
    wait_seconds(&lab, 2).await;
    assert!(is_ready(&lab, 0));
}

#[tokio::test(start_paused = true)]
async fn choosing_and_preparing_do_not_wait_for_the_rest() {
    let (lab, reads) = slow_lab(Duration::from_secs(3));
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    lab.engine.refresh().await;
    assert_eq!(reads(), 1, "resting");
    lab.engine.choose(0, "ana2".into()).await.unwrap();
    lab.engine.refresh().await;
    assert_eq!(reads(), 2);
    lab.run(Action::CancelAssignment).await;
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    assert_eq!(reads(), 3);

    // Also when it was chosen in the middle of a reading.
    lab.engine.choose(0, "ana2".into()).await.unwrap();
    let engine = lab.engine.clone();
    let reading = tokio::spawn(async move { engine.refresh().await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(reads(), 4);
    lab.engine.choose(0, "ana".into()).await.unwrap();
    reading.await.unwrap();
    lab.engine.refresh().await;
    assert_eq!(reads(), 5);
}

#[tokio::test(start_paused = true)]
async fn everything_else_is_checked_while_the_list_moves() {
    let lab = lab_in(Mode::AssignmentPreparing).await;
    lab.engine.refresh().await;
    // Reading the list never ends.
    let _reading = lab.engine.roster.lock().await;
    let engine = lab.engine.clone();
    let looking = tokio::spawn(async move { engine.refresh().await });
    tokio::time::sleep(Duration::from_secs(1)).await;
    let healthy = lab.engine.snapshot().health;
    assert!(healthy.obs.is_ok() && healthy.displays.is_ok());
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: true });
    lab.system.take_changes();
    tokio::time::sleep(Duration::from_secs(4)).await;
    assert_eq!((renames(&lab), title_problem(&lab)), (1, None));
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.system.simulate(SimulatorChange::TvConnected { on: false });
    tokio::time::sleep(Duration::from_secs(4)).await;
    let health = lab.engine.snapshot().health;
    assert!(!health.obs.is_ok() && !health.displays.is_ok());
    assert!(!looking.is_finished());
    looking.abort();
}

#[tokio::test(start_paused = true)]
async fn a_title_changed_while_the_list_moves_is_always_noted() {
    // Whenever the reading ends during the look.
    for moment in (0..300).step_by(10) {
        let lab = lab_in(Mode::AssignmentPreparing).await;
        lab.engine.refresh().await;
        let reading = lab.engine.roster.lock().await;
        let engine = lab.engine.clone();
        let looking = tokio::spawn(async move { engine.refresh().await });
        tokio::time::sleep(Duration::from_secs(1)).await;
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: true });
        let naming = async {
            while lab.engine.naming.try_lock().is_ok() {
                tokio::time::sleep(Duration::from_millis(1)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(5), naming).await.unwrap();
        tokio::time::sleep(Duration::from_millis(moment)).await;
        drop(reading);
        looking.await.unwrap();
        let named = lab.engine.snapshot().log.iter().filter(|entry| entry.text.contains("y ahora «")).count();
        assert_eq!(named, 1, "{moment}");
    }
}

/// Everything in the files of the lab, which are of the days the test takes.
fn written(lab: &Lab) -> String {
    lab.engine.log_file().flush();
    let mut files: Vec<PathBuf> =
        std::fs::read_dir(lab.dir.join("logs")).unwrap().map(|entry| entry.unwrap().path()).collect();
    files.sort();
    files.into_iter().map(|file| std::fs::read_to_string(file).unwrap()).collect()
}

/// The lines of one kind, without the time of day.
fn lines(text: &str, tag: &str) -> Vec<String> {
    let tag = format!(" [{tag}] ");
    text.lines().filter_map(|line| line.split_once(&tag)).map(|(_, text)| text.into()).collect()
}

#[tokio::test(start_paused = true)]
async fn the_file_says_how_going_through_the_list_went_without_names() {
    let lab = Lab::new();
    lab.system.set_in_sight(2);
    lab.engine.prepare(&["Nadie Así".into()]).await.unwrap();
    wait_seconds(&lab, 10).await;
    let trips = || written(&lab).lines().filter(|line| line.contains("Lista de Zoom recorrida")).count();
    assert_eq!(trips(), 1, "once each time it is gone through, not each time it is read");
    assert!(written(&lab).contains("Lista de Zoom recorrida: el título dice 6, vistas 6, completa"));
}

#[tokio::test(start_paused = true)]
async fn the_file_keeps_what_was_done_and_how_long_it_took() {
    let mut config = Config::simulated();
    config.obs.password = "secreta".into();
    let lab = Lab::with_config(config.clone());
    lab.engine.connect().await;
    lab.engine.save_config(config).await.unwrap();
    lab.run(Action::PutSpeaker).await;
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::NoEffect, after: 0 }) });
    lab.run(Action::ShowImage).await;
    let text = written(&lab);

    let about = concat!("Se abrió la app: versión ", env!("CARGO_PKG_VERSION"), ", app simulada");
    assert_eq!(lines(&text, "nota")[0], about, "{text}");
    for entry in lab.engine.snapshot().log {
        assert!(text.contains(&entry.text), "{}: {text}", entry.text);
    }
    let times = lines(&text, "tiempo");
    let expected = ["Paso «Mostrar al discursante en las teles»: ", "Acción «Poner discursante en las teles»: "];
    assert!(expected.iter().all(|what| times.iter().any(|line| line.starts_with(what))), "{times:?}");
    let failed: Vec<_> = times.iter().filter(|line| line.ends_with(" s (falló)")).collect();
    assert!(failed.len() == 2 && failed[0].starts_with("Paso") && failed[1].starts_with("Acción"), "{times:?}");
    assert!(!text.contains("secreta"));
}

#[tokio::test(start_paused = true)]
async fn an_action_that_does_not_start_also_has_its_time() {
    let lab = Lab::new();
    lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
    lab.engine.run(Action::PutSpeaker).await.unwrap_err();
    let times = lines(&written(&lab), "tiempo");
    assert!(times.len() == 1 && times[0].starts_with("Acción «Poner discursante en las teles»: "), "{times:?}");
    assert!(times[0].ends_with("(falló)"), "{times:?}");
}

#[tokio::test(start_paused = true)]
async fn every_ten_minutes_the_file_says_how_long_the_app_takes_by_itself() {
    let (lab, _) = slow_lab(Duration::from_millis(1500));
    let summaries = |lab: &Lab| -> Vec<String> {
        lines(&written(lab), "tiempo").into_iter().filter(|line| line.starts_with("Resumen")).collect()
    };
    wait_seconds(&lab, 500).await;
    assert!(summaries(&lab).is_empty(), "not one for each look");
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    wait_seconds(&lab, 120).await;
    let found = summaries(&lab);
    assert!(found.len() == 1 && found[0].starts_with("Resumen de 10 min. Revisiones automáticas: "), "{found:?}");
    assert!(found[0].contains("promedio 1.500 s, máximo 1.500 s"), "{found:?}");
    assert!(found[0].ends_with("Lecturas que agotaron su tiempo: 0"), "{found:?}");

    // What is left goes when the app closes.
    lab.engine.close_log();
    assert!(summaries(&lab).len() == 2 && written(&lab).trim_end().ends_with("Se cerró la app"));
}

#[tokio::test(start_paused = true)]
async fn readings_that_zoom_does_not_answer_are_counted() {
    let (lab, reads) = slow_lab(Duration::from_secs(60));
    lab.engine.prepare(&["Ana López".into()]).await.unwrap();
    wait_seconds(&lab, 60).await;
    lab.engine.close_log();
    let count = reads();
    assert!(count > 1);
    let text = written(&lab);
    assert!(text.contains(&format!("Lecturas que agotaron su tiempo: {count}\n")), "{count}: {text}");
}

#[tokio::test(start_paused = true)]
async fn renames_that_repeat_are_one_line_for_each_window() {
    let lab = Lab::just_opened(Config::simulated());
    lab.engine.refresh().await;
    lab.run(Action::PutSpeaker).await;
    for _ in 0..11 {
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: false });
        lab.system.simulate(SimulatorChange::JwOpen { on: false });
        lab.system.simulate(SimulatorChange::SecondWindowOpen { on: true });
        lab.system.simulate(SimulatorChange::JwOpen { on: true });
        lab.engine.refresh().await;
    }
    let renamed = |entry: &&LogEntry| entry.text.contains("se llamaba");
    let log = lab.engine.snapshot().log;
    let shown: Vec<_> = log.iter().filter(renamed).collect();
    assert_eq!(shown.len(), 2, "{shown:?}");
    assert!(shown.iter().all(|entry| entry.text.ends_with(" (12 veces)")), "{shown:?}");
    assert!(renamed(&&log[0]) && log[0].text.contains("JW Library"), "with the last time, at the top");
    assert!(log.iter().any(|entry| entry.text == Action::PutSpeaker.label()), "the actions are still there");
    let written = written(&lab);
    assert_eq!(written.matches("se llamaba").count(), 24, "the file has each one");
    assert!(!written.contains("veces)"));
}

#[tokio::test(start_paused = true)]
async fn a_file_that_cannot_be_written_is_told_once_and_stops_nothing() {
    let system = MockSystem::new(Duration::ZERO);
    let dir = test_dir();
    // A file where the folder goes.
    std::fs::write(dir.join("logs"), "").unwrap();
    let engine = Engine::new(system.platform(), &dir, Config::simulated(), |_| {});
    let told = |engine: &Engine| {
        engine.snapshot().log.iter().filter(|entry| entry.text.contains("archivo de registro")).count()
    };
    engine.log_file().flush();
    engine.refresh().await;
    assert!(engine.snapshot().warning.unwrap().contains("archivo de registro"));
    engine.run(Action::PutSpeaker).await.unwrap();
    assert_eq!(engine.snapshot().state, AppState::SpeakerOnTv);
    for _ in 0..3 {
        engine.log_file().flush();
        engine.refresh().await;
    }
    assert_eq!(told(&engine), 1);

    std::fs::remove_file(dir.join("logs")).unwrap();
    engine.run(Action::EndSpeech).await.unwrap();
    engine.log_file().flush();
    engine.refresh().await;
    assert_eq!((engine.snapshot().warning, told(&engine)), (None, 1), "the notice goes away");
}

/// The copies that were set aside, with what the log says about them.
fn copies(lab: &Lab) -> Vec<String> {
    let log = lab.engine.snapshot().log;
    std::fs::read_dir(&lab.dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.to_string_lossy().contains("damaged"))
        .map(|path| {
            assert!(log.iter().any(|entry| entry.text.contains(&*path.to_string_lossy())), "{log:?}");
            std::fs::read_to_string(path).unwrap()
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn each_file_that_cannot_be_used_has_its_own_warning_and_its_copy() {
    let lab = Lab::new();
    let bad = r#"{"timing":{"stepSeconds":0}}"#;
    std::fs::write(lab.dir.join("config.json"), bad).unwrap();
    std::fs::write(lab.dir.join("assignments.json"), "[ roto").unwrap();
    let lab = lab.reopen();
    let warning = lab.engine.snapshot().warning.unwrap();
    assert!(warning.contains("no es válida") && warning.contains("nombres guardados está dañado"), "{warning}");
    assert!(lab.engine.snapshot().saved_assignments.is_empty());
    assert_eq!(copies(&lab), Vec::<String>::new());

    lab.engine.save_config(Config::simulated()).await.unwrap();
    let warning = lab.engine.snapshot().warning.unwrap();
    assert!(!warning.contains("no es válida") && warning.contains("nombres guardados"), "{warning}");
    assert_eq!(copies(&lab), [bad]);

    lab.engine.save_assignment(&["Ana".into()]).unwrap();
    assert_eq!(lab.engine.snapshot().warning, None);
    let mut kept = copies(&lab);
    kept.sort();
    assert_eq!(kept, ["[ roto", bad]);
}

/// A lab of the trial app where the panel takes a second to read, and closing a menu takes `closing`.
fn checking_lab(closing: Duration) -> (Lab, Arc<Mutex<Vec<String>>>) {
    let calls = Arc::<Mutex<Vec<String>>>::default();
    let kept = calls.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| {
        let slow = SlowZoom { took: Duration::from_secs(1), calls: kept, closing, ..SlowZoom::new(&platform) };
        Platform { zoom: Some(Arc::new(slow)), trial: true, ..platform }
    });
    (lab, calls)
}

/// "Revisar sistema" in the middle of reading the panel, and everything it reports.
async fn half_checked(lab: &Lab) -> (tokio::task::JoinHandle<Result<(), String>>, Arc<Mutex<Vec<SystemCheck>>>) {
    let reports = Arc::<Mutex<Vec<SystemCheck>>>::default();
    let (engine, sink) = (lab.engine.clone(), reports.clone());
    let check =
        tokio::spawn(async move { engine.check_system(|check| sink.lock().unwrap().push(check.clone())).await });
    tokio::time::sleep(Duration::from_millis(500)).await;
    let label = "Panel de participantes".to_string();
    assert_eq!(reports.lock().unwrap().last().unwrap().stage, CheckStage::Checking { label });
    (check, reports)
}

#[tokio::test(start_paused = true)]
async fn the_system_check_says_whether_the_virtual_camera_is_on() {
    let lab = Lab::new();
    let label = "Cámara virtual de OBS";
    let items = lab.check_system().await;
    let after = items.iter().position(|item| item.label == "Escenas de OBS").unwrap() + 1;
    assert_eq!((items[after].label.as_str(), items[after].status), (label, CheckStatus::Ok));

    lab.system.simulate(SimulatorChange::VirtualCamera { on: false });
    let (status, detail) = lab.check(&lab.check_system().await, label);
    assert!(status == CheckStatus::Problem && detail.contains("Iniciar cámara virtual"), "{detail}");
    assert!(!lab.system.simulator_state().virtual_camera, "it only looks");

    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    let (status, detail) = lab.check(&lab.check_system().await, label);
    assert_eq!((status, detail), (CheckStatus::Problem, crate::platform::PlatformError::ObsDisconnected.to_string()));
}

#[tokio::test(start_paused = true)]
async fn each_result_is_reported_as_soon_as_it_is_there() {
    let (lab, _) = checking_lab(Duration::ZERO);
    let (check, reports) = half_checked(&lab).await;
    let found = reports.lock().unwrap().last().unwrap().items.len();
    assert!(found > 7, "{found}");
    check.await.unwrap().unwrap();
    let reports = reports.lock().unwrap();
    assert!(reports[0].items.is_empty(), "nothing from another check");
    for pair in reports.windows(2) {
        assert!(pair[1].items.len() <= pair[0].items.len() + 1, "one by one");
    }
    let labels: Vec<&String> = reports.last().unwrap().items.iter().map(|item| &item.label).collect();
    let looked: Vec<&String> = reports
        .iter()
        .filter_map(|check| if let CheckStage::Checking { label } = &check.stage { Some(label) } else { None })
        .collect();
    assert_eq!(looked[1..], labels[1..], "it says what it is looking at");
    let ended = reports.iter().filter(|check| check.stage == CheckStage::Done).count();
    assert_eq!((ended, &reports.last().unwrap().stage), (1, &CheckStage::Done));
}

#[tokio::test(start_paused = true)]
async fn an_action_stops_the_system_check_and_waits_for_zoom() {
    // Closing the menu may never end, and the action cannot wait forever.
    for (closing, waited) in [(1, 1), (60, 12)] {
        let (lab, calls) = checking_lab(Duration::from_secs(closing));
        let (check, reports) = half_checked(&lab).await;
        let found = reports.lock().unwrap().last().unwrap().items.clone();
        let engine = lab.engine.clone();
        let start = Instant::now();
        let action = tokio::spawn(async move { engine.run(Action::PutSpeaker).await });
        tokio::time::sleep(Duration::from_millis(900)).await;
        assert!(lab.system.take_changes().is_empty(), "no step yet");
        assert!(lab.seen.lock().unwrap().last().unwrap().running.is_some(), "and the screen says that it started");
        action.await.unwrap().unwrap();
        assert!(start.elapsed() >= Duration::from_secs(waited), "{:?}", start.elapsed());
        assert!(start.elapsed() < Duration::from_secs(waited + 2), "{:?}", start.elapsed());
        assert_eq!(calls.lock().unwrap().contains(&"settled".to_string()), closing == 1);
        assert_eq!(lab.state(), AppState::SpeakerOnTv);

        check.await.unwrap().unwrap();
        let last = reports.lock().unwrap().last().unwrap().clone();
        assert_eq!(last, SystemCheck { items: found, stage: CheckStage::Stopped }, "what was seen stays");
        // And another one can start.
        lab.check_system().await;
    }
}

#[tokio::test(start_paused = true)]
async fn an_action_does_not_wait_when_nothing_is_being_checked() {
    let (lab, calls) = checking_lab(Duration::from_secs(2));
    lab.run(Action::PutSpeaker).await;
    assert!(!calls.lock().unwrap().contains(&"settled".to_string()));
}

#[tokio::test(start_paused = true)]
async fn everything_that_uses_the_equipment_stops_the_system_check() {
    for case in ["projector", "window", "zoom", "update"] {
        let (lab, _) = checking_lab(Duration::ZERO);
        lab.engine.check_for_update().await;
        let (check, reports) = half_checked(&lab).await;
        match case {
            "projector" => lab.engine.open_projector().await.unwrap(),
            "window" => drop(lab.engine.test_window(WindowRole::ZoomMain, window_test::WindowTest::Raise).await),
            "zoom" => drop(lab.engine.test_zoom("jose".into(), zoom_test::ZoomTest::Check).await.unwrap()),
            _ => lab.engine.install_update().await.unwrap(),
        }
        check.await.unwrap().unwrap();
        assert_eq!(reports.lock().unwrap().last().unwrap().stage, CheckStage::Stopped, "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn there_is_one_check_at_a_time_and_none_during_an_action() {
    let (lab, _) = checking_lab(Duration::ZERO);
    let (check, _) = half_checked(&lab).await;
    assert!(lab.engine.check_system(|_| panic!("it did not start")).await.unwrap_err().contains("Ya hay una revisión"));
    assert!(lab.engine.read_zoom().await.unwrap_err().contains("Ya hay una revisión"));
    check.await.unwrap().unwrap();

    assert!(lab.engine.snapshot().can_check);
    let during = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(!lab.engine.snapshot().can_check);
        let wait = "Espera a que termine la acción en curso.";
        assert_eq!(lab.engine.check_system(|_| panic!("it did not start")).await.unwrap_err(), wait);
        assert_eq!(lab.engine.read_zoom().await.unwrap_err(), wait);
    };
    tokio::join!(lab.run(Action::PutSpeaker), during);
    assert!(lab.engine.snapshot().can_check);
}

#[tokio::test(start_paused = true)]
async fn an_action_stops_the_reading_of_the_trial_app() {
    let lab = Lab::trial();
    lab.system.set_in_sight(1);
    let engine = lab.engine.clone();
    let reading = tokio::spawn(async move { engine.read_zoom().await });
    tokio::time::sleep(Duration::from_millis(60)).await;
    lab.run(Action::PutSpeaker).await;
    let row = lab.system.first_row();
    assert!(row > 0, "it was moving the list");
    assert!(reading.await.unwrap().unwrap_err().contains("La lectura se detuvo"));
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(lab.system.first_row(), row, "and it went no further");
}

#[tokio::test(start_paused = true)]
async fn why_a_light_is_red_goes_to_the_file_only_when_it_changes() {
    let lab = Lab::new();
    lab.engine.connect().await;
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    for _ in 0..3 {
        lab.engine.refresh().await;
    }
    let reason = reason(&lab.engine.snapshot().health.jw);
    lab.system.simulate(SimulatorChange::JwOpen { on: true });
    for _ in 0..3 {
        lab.engine.refresh().await;
    }
    let notes = lines(&written(&lab), "nota");
    let about_jw: Vec<_> = notes.iter().filter(|note| note.starts_with("Indicador JW Library: ")).collect();
    let expected = ["listo".into(), format!("con problema. {reason}"), "listo".into()];
    assert_eq!(
        about_jw,
        expected.map(|text: String| format!("Indicador JW Library: {text}")).iter().collect::<Vec<_>>()
    );
    let seen = lab.engine.snapshot().log;
    assert!(seen.iter().all(|entry| !entry.text.contains("Indicador")), "on screen it is under the light");
}

#[tokio::test(start_paused = true)]
async fn the_lists_of_obs_say_why_they_are_empty() {
    let lab = Lab::new();
    let scene = Config::simulated().obs.projector_scene;
    assert!(!lab.engine.scenes().await.unwrap().is_empty());
    assert!(!lab.engine.scene_sources(&scene).await.unwrap().is_empty());

    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    let problem = crate::platform::PlatformError::ObsDisconnected.to_string();
    assert_eq!(lab.engine.scenes().await.unwrap_err(), problem);
    assert_eq!(lab.engine.scene_sources(&scene).await.unwrap_err(), problem);
}

/// Parts with a bug that can be turned on and off.
#[derive(Clone, Default)]
struct Bug(Arc<std::sync::atomic::AtomicBool>);

impl Bug {
    fn set(&self, on: bool) {
        self.0.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    fn strike(&self) {
        assert!(!self.0.load(std::sync::atomic::Ordering::Relaxed), "a bug for this test");
    }
}

struct BuggyDisplays(Arc<dyn Displays>, Bug);

#[async_trait::async_trait]
impl Displays for BuggyDisplays {
    async fn list(&self) -> Answer<Vec<Display>> {
        self.1.strike();
        self.0.list().await
    }
}

/// Keys that cannot be applied, which is part of connecting.
struct BuggyShortcuts(Bug);

impl crate::platform::Shortcuts for BuggyShortcuts {
    fn check(&self, _: &ShortcutConfig) -> Result<(), String> {
        Ok(())
    }
    fn apply(&self, _: &ShortcutConfig) -> AppliedShortcuts {
        self.0.strike();
        AppliedShortcuts::default()
    }
}

fn buggy_lab() -> (Lab, Bug) {
    let bug = Bug::default();
    let kept = bug.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| {
        let displays = Arc::new(BuggyDisplays(platform.displays.clone(), kept));
        Platform { displays, ..platform }
    });
    (lab, bug)
}

fn automatic_problem(lab: &Lab) -> Option<String> {
    lab.engine.snapshot().automatic_problem
}

#[tokio::test(start_paused = true)]
async fn a_bug_in_the_automatic_check_is_told_once_and_does_not_end_it() {
    let (lab, bug) = buggy_lab();
    lab.engine.connect().await;
    assert_eq!(automatic_problem(&lab), None);

    bug.set(true);
    for _ in 0..3 {
        lab.engine.refresh().await;
    }
    assert!(automatic_problem(&lab).unwrap().contains("La revisión automática falló"));
    assert_eq!(errors(&lab), 1, "only the first time");
    // Nothing stays locked, and the rest works.
    assert!(lab.engine.naming.try_lock().is_ok() && lab.engine.roster.try_lock().is_ok());
    assert!(lab.seen.lock().unwrap().last().unwrap().automatic_problem.is_some(), "the screen knows");

    bug.set(false);
    lab.engine.refresh().await;
    assert_eq!((automatic_problem(&lab), errors(&lab)), (None, 1));
    lab.run(Action::PutSpeaker).await;
}

#[tokio::test(start_paused = true)]
async fn a_bug_while_connecting_does_not_stop_the_look() {
    let bug = Bug::default();
    let kept = bug.clone();
    let lab = Lab::with_platform(Config::simulated(), |platform| Platform {
        shortcuts: Some(Arc::new(BuggyShortcuts(kept))),
        ..platform
    });
    bug.set(true);
    lab.engine.connect().await;
    assert!(automatic_problem(&lab).is_some());
    assert!(lab.engine.snapshot().health.displays.is_ok(), "the rest was looked at");
    lab.engine.refresh().await;
    assert!(automatic_problem(&lab).is_some(), "another thing that ends well does not solve it");
    bug.set(false);
    lab.engine.connect().await;
    assert_eq!(automatic_problem(&lab), None);
}

#[tokio::test(start_paused = true)]
async fn a_look_that_an_action_skipped_does_not_clear_the_notice() {
    let (lab, bug) = buggy_lab();
    bug.set(true);
    lab.engine.refresh().await;
    bug.set(false);
    let during = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(lab.engine.snapshot().running.is_some());
        lab.engine.refresh().await;
        assert!(automatic_problem(&lab).is_some());
    };
    tokio::join!(lab.run(Action::PutSpeaker), during);
}

#[tokio::test(start_paused = true)]
async fn a_bug_with_the_state_in_hand_does_not_lock_it() {
    let lab = Lab::new();
    let engine = lab.engine.clone();
    let failed = automatic::caught(async move {
        let _inner = engine.inner();
        panic!("a bug for this test");
    });
    assert!(failed.await.is_none());
    lab.engine.refresh().await;
    lab.run(Action::PutSpeaker).await;
}

#[tokio::test(start_paused = true)]
async fn a_bug_in_the_system_check_is_explained_and_another_one_can_start() {
    let (lab, bug) = buggy_lab();
    bug.set(true);
    assert!(lab.engine.check_system(|_| {}).await.unwrap_err().contains("error inesperado"));
    bug.set(false);
    lab.check_system().await;
}

#[tokio::test(start_paused = true)]
async fn the_report_has_what_is_needed_and_nothing_private() {
    let mut config = Config::simulated();
    config.obs.password = "secreta".into();
    let lab = Lab::with_config(config.clone());
    lab.engine.connect().await;
    assert!(lab.engine.report().contains("No se ha hecho desde que se abrió la app"));
    assert!(lab.engine.report().contains("AVISOS ACTIVOS\nNinguno\n"));
    lab.engine.save_config(config).await.unwrap();
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.check_system().await;
    lab.run(Action::PutSpeaker).await;
    lab.system.simulate(SimulatorChange::ProjectorOpen { on: false });
    wait_seconds(&lab, 6).await;
    let report = lab.engine.report();
    let snapshot = lab.engine.snapshot();

    let about = concat!("App: versión ", env!("CARGO_PKG_VERSION"), ", app simulada");
    let day = chrono::Local::now().format("%Y-%m-%d ").to_string();
    for part in [
        about,
        &day,
        "ESTADO\nMostrando discursante\n",
        "INDICADORES\nOBS (simulado): listo\n",
        &format!("JW Library (simulado): con problema. {}", reason(&snapshot.health.jw)),
        &tv_problem(&lab).expect("the projector is closed"),
        "[problema] Ventana multimedia de JW Library",
        "[listo] Escenas de OBS",
        "CARPETA DEL REGISTRO\n",
    ] {
        assert!(report.contains(part), "{part}: {report}");
    }
    assert!(report.trim_end().ends_with("logs"), "{report}");
    for entry in &snapshot.log {
        assert!(report.contains(&entry.text), "{}: {report}", entry.text);
    }
    assert!(!report.contains("secreta") && !report.contains("No se ha hecho"), "{report}");
}

#[tokio::test(start_paused = true)]
async fn the_report_says_that_the_check_was_stopped() {
    let (lab, _) = checking_lab(Duration::ZERO);
    let (check, _) = half_checked(&lab).await;
    lab.run(Action::PutSpeaker).await;
    check.await.unwrap().unwrap();
    let report = lab.engine.report();
    assert!(report.contains("Se detuvo a la mitad porque empezó una acción\n[listo]"), "{report}");
}

#[tokio::test(start_paused = true)]
async fn nobody_is_named_in_the_report() {
    let lab = Lab::new();
    lab.engine.save_assignment(&["Hno. Beltrán".into(), "Noemí".into()]).unwrap();
    lab.go_to(Mode::AssignmentLive).await;
    lab.system.simulate(SimulatorChange::Fault { fault: Some(Fault { kind: FaultKind::Error, after: 0 }) });
    lab.camera("maria", false);
    wait_seconds(&lab, 6).await;
    // These names are only in the log.
    lab.engine.inner().add_log(LogLevel::Info, "Hno. Beltrán y José Ramírez; JOSÉ RAMÍREZ, Noemí");
    let logged: String = lab.engine.snapshot().log.iter().map(|entry| entry.text.clone()).collect();
    assert!(logged.contains("José Ramírez") && logged.contains("María Torres"), "{logged}");

    let report = lab.engine.report();
    let zoom = lab.system.platform().zoom.unwrap();
    let everybody = zoom.participants(&Config::simulated()).await.unwrap().people;
    let names: Vec<String> = everybody.into_iter().map(|person| person.name).collect();
    for name in names.iter().map(String::as_str).chain(["Beltrán", "Noemí", "Ramírez", "Torres"]) {
        assert!(!report.contains(name), "{name}: {report}");
    }
    let line = report.lines().find(|line| line.contains("; ")).unwrap();
    let numbers: Vec<&str> =
        line.split("Persona ").skip(1).map(|text| text.split([' ', ';', ',']).next().unwrap()).collect();
    assert!(numbers.len() == 4 && numbers[1] == numbers[2] && numbers[0] != numbers[1], "{line}");
    assert_eq!(lab.engine.report().lines().find(|line| line.contains("; ")).unwrap(), line, "always the same");

    // After opening again, who was in the assignment and in the saved list are still known.

    let again = lab.reopen();
    again.engine.inner().add_log(LogLevel::Info, "Noemí y JOSÉ RAMÍREZ");
    let report = again.engine.report();
    assert!(!report.contains("Noemí") && !report.contains("RAMÍREZ"), "{report}");
}

#[tokio::test(start_paused = true)]
async fn the_report_goes_further_back_than_the_screen() {
    let lab = Lab::new();
    for number in 0..LOG_KEPT + 10 {
        lab.engine.inner().add_log(LogLevel::Info, format!("línea {number}."));
    }
    assert_eq!(lab.engine.snapshot().log.len(), LOG_LIMIT);
    let report = lab.engine.report();
    assert!(report.contains(" línea 10.\n") && !report.contains(" línea 9.\n"));
    assert!(report.find(" línea 10.") < report.find(" línea 11."), "oldest first");
    assert!(report.contains(&format!("Solo las últimas {LOG_KEPT} líneas")));
}
