//! Whole sequences against the simulated system. Time is paused, so timeouts are instant.

use super::*;
use crate::platform::mock::{Fault, FaultKind, MockSystem, SimulatorChange};
use crate::storage::test_dir;

const JW: &str = "JW Library multimedia (simulado)";
const SPEAKER: &str = "Zoom segunda (simulado)";
const ZOOM: &str = "Zoom principal (simulado)";

struct Lab {
    engine: Arc<Engine>,
    system: Arc<MockSystem>,
    seen: Arc<Mutex<Vec<Snapshot>>>,
}

impl Lab {
    fn new() -> Self {
        Self::with_config(Config::simulated())
    }

    fn with_config(config: Config) -> Self {
        let system = MockSystem::new(Duration::from_millis(50));
        let seen: Arc<Mutex<Vec<Snapshot>>> = Arc::default();
        let sink = seen.clone();
        let engine = Engine::new(system.platform(), &test_dir(), config, true, move |snapshot| {
            sink.lock().unwrap().push(snapshot)
        });
        Self { engine: Arc::new(engine), system, seen }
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
        assert_eq!(self.on_tv(), JW);
        assert_eq!(self.scene(), "Discursante");
        assert!(self.system.spotlighted().is_empty());
        assert_eq!(self.system.main_zoom_placement().display, 1);
        assert!(self.engine.snapshot().slots.is_empty());
    }
}

const MODES: [Mode; 5] =
    [Mode::Idle, Mode::SpeakerOnTv, Mode::ImageShown, Mode::AssignmentPreparing, Mode::AssignmentLive];

/// Every button that runs steps, with the state it starts from.
const SEQUENCES: [(Mode, Action); 8] = [
    (Mode::Idle, Action::PutSpeaker),
    (Mode::SpeakerOnTv, Action::ShowImage),
    (Mode::ImageShown, Action::HideImage),
    (Mode::SpeakerOnTv, Action::EndSpeech),
    (Mode::AssignmentPreparing, Action::StartAssignment),
    (Mode::AssignmentLive, Action::EndAssignment),
    (Mode::ImageShown, Action::Restore),
    (Mode::AssignmentLive, Action::Restore),
];

#[tokio::test(start_paused = true)]
async fn case_one_shows_and_hides_an_image() {
    let lab = Lab::new();
    lab.run(Action::PutSpeaker).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SPEAKER));

    lab.run(Action::ShowImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::ImageShown, JW));
    assert_eq!(lab.scene(), "Audio y video");
    assert_eq!(lab.system.spotlighted(), ["own"]);

    lab.run(Action::HideImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SPEAKER));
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
    lab.engine.refresh().await;
    assert!(lab.engine.snapshot().allowed.contains(&Action::StartAssignment));

    lab.run(Action::StartAssignment).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::AssignmentLive, ZOOM));
    assert_eq!(lab.system.spotlighted(), ["jose", "maria"]);

    lab.run(Action::EndAssignment).await;
    lab.assert_normal();
    assert_eq!(lab.system.main_zoom_placement(), before);
}

#[tokio::test(start_paused = true)]
async fn an_assignment_for_one_can_use_the_second_window() {
    let mut config = Config::simulated();
    config.zoom.assignment_window = crate::config::ZoomWindow::Second;
    let lab = Lab::with_config(config);
    lab.camera("jose", true);
    lab.engine.prepare(&["José".into(), " ".into()]).await.unwrap();
    lab.run(Action::StartAssignment).await;
    assert_eq!((lab.on_tv().as_str(), lab.system.spotlighted()), (SPEAKER, vec!["jose".to_string()]));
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
                    assert_eq!((kind, target), (FaultKind::NoEffect, Mode::Idle), "{case}");
                    lab.assert_normal();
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
                assert_eq!(snapshot.allowed, [Action::Restore, Action::ConfirmManual], "{case}");
                assert_eq!(snapshot.log[0].level, LogLevel::Error, "{case}");

                // Either way out must work.
                lab.run(Action::ConfirmManual).await;
                assert_eq!(lab.state(), target.into(), "{case}");
            }
        }
    }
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
    for mode in MODES {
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
    assert_eq!(lab.system.take_changes().len(), 1);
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
    assert_eq!(progress, [(1, 3), (2, 3), (3, 3)]);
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
    lab.run(Action::PutSpeaker).await;
    assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("Configuración")));
}

#[tokio::test(start_paused = true)]
async fn the_system_check_reports_each_problem() {
    let lab = Lab::new();
    assert!(lab.engine.check_system().await.iter().all(|item| item.ok));
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.system.simulate(SimulatorChange::TvConnected { on: false });
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    let failed: Vec<String> =
        lab.engine.check_system().await.into_iter().filter(|item| !item.ok).map(|item| item.label).collect();
    assert_eq!(
        failed,
        [
            "Pantallas",
            "OBS",
            "Escenas de OBS",
            "Reunión de Zoom",
            "Nuestra cámara en Zoom",
            "Ventana multimedia de JW Library"
        ]
    );
    let health = lab.engine.snapshot().health;
    assert_eq!(health, Health::default());
}

#[tokio::test(start_paused = true)]
async fn settings_survive_a_restart() {
    let dir = test_dir();
    let system = MockSystem::new(Duration::ZERO);
    let open = || Engine::new(system.platform(), &dir, Config::simulated(), true, |_| {});
    let mut config = Config::simulated();
    config.obs.tv_scene = "Partes".into();
    let engine = open();
    engine.save_config(config.clone()).await.unwrap();
    engine.save_assignment(&["Ana".into()]).unwrap();

    let reopened = open();
    assert_eq!(reopened.config(), config);
    assert_eq!(reopened.snapshot().saved_assignments, [["Ana".to_string()]]);
}
