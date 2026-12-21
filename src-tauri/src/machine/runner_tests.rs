//! Whole sequences against the simulated system. Time is paused, so timeouts are instant.

use super::*;
use crate::checks::CheckStatus;
use crate::config::ShortcutConfig;
use crate::platform::mock::{Fault, FaultKind, MockSystem, SimulatorChange};
use crate::platform::{Shortcuts, Source};
use crate::storage::test_dir;

const JW: &str = "JW Library multimedia (simulado)";
const SPEAKER: &str = "Zoom segunda (simulado)";
const ZOOM: &str = "Zoom principal (simulado)";
const SPEAKER_RENAMED: &str = "Zoom segunda (simulado) - Teles";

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
        let engine =
            Engine::new(system.platform(), &test_dir(), config, move |snapshot| sink.lock().unwrap().push(snapshot));
        Self { engine: Arc::new(engine), system, seen }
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
        let engine = Engine::new(platform, &test_dir(), Config::simulated(), |_| {});
        Self { engine: Arc::new(engine), system, seen: Arc::default() }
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
    assert_eq!((lab.on_tv().as_str(), lab.system.spotlighted()), (SPEAKER_RENAMED, vec!["jose".to_string()]));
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
    assert!(lab.engine.check_system().await.iter().all(|item| item.status == CheckStatus::Ok));
    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.system.simulate(SimulatorChange::TvConnected { on: false });
    lab.system.simulate(SimulatorChange::JwOpen { on: false });
    lab.system.simulate(SimulatorChange::InMeeting { on: false });
    let failed: Vec<String> = lab
        .engine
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
            "Reunión de Zoom",
            "Nuestra cámara en Zoom",
            // Without the TVs it cannot be on them.
            "Segunda ventana de Zoom",
            "Ventana multimedia de JW Library"
        ]
    );
    let health = lab.engine.snapshot().health;
    assert_eq!(health, Health { zoom: Some(false), ..Health::default() });
}

#[tokio::test(start_paused = true)]
async fn settings_survive_a_restart() {
    let dir = test_dir();
    let system = MockSystem::new(Duration::ZERO);
    let open = || Engine::new(system.platform(), &dir, Config::simulated(), |_| {});
    let mut config = Config::simulated();
    config.obs.tv_scene = "Partes".into();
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

/// An update was found and Zoom is closed.
async fn lab_with_update() -> Lab {
    let lab = Lab::new();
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
async fn only_the_simulated_meeting_can_be_ignored() {
    let system = MockSystem::new(Duration::ZERO);
    let engine = Engine::new(system.platform(), &test_dir(), Config::simulated(), |_| {}).ignoring_meeting();
    engine.check_for_update().await;
    assert_eq!(engine.snapshot().update.unwrap().blocked, None);
    engine.run(Action::PutSpeaker).await.unwrap();
    assert!(engine.install_update().await.is_err(), "the state still blocks it");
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
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::ImageShown, JW));
    assert_eq!(lab.scene(), "Audio y video");
    assert!(task().unwrap().contains("destaca nuestra cámara"));
    assert!(lab.system.spotlighted().is_empty(), "the app must not touch Zoom");

    // Taking the image down does not depend on having confirmed.
    lab.run(Action::HideImage).await;
    assert_eq!((lab.state(), lab.on_tv().as_str()), (AppState::SpeakerOnTv, SPEAKER));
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
    assert_eq!(remaining, ["Cambiar OBS a la escena de las teles", "Destacar nuestra cámara en Zoom"]);
    // The list already says it.
    assert_eq!(lab.engine.snapshot().zoom_task, None);
    lab.run(Action::ConfirmManual).await;
    assert_eq!((lab.state(), lab.engine.snapshot().zoom_task), (AppState::ImageShown, None));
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
    let items = lab.engine.check_system().await;
    assert!(items.iter().all(|item| item.status != CheckStatus::Problem));
    let by_hand: Vec<_> =
        items.iter().filter(|item| item.status == CheckStatus::ByHand).map(|item| item.label.as_str()).collect();
    assert_eq!(by_hand, ["Reunión de Zoom", "Nuestra cámara en Zoom"]);
    assert_eq!(lab.engine.snapshot().health.zoom, None);
}

#[tokio::test(start_paused = true)]
async fn obs_can_go_away_and_come_back() {
    let lab = Lab::new();
    lab.engine.connect().await;
    assert!(lab.engine.snapshot().health.obs);

    lab.system.simulate(SimulatorChange::ObsConnected { on: false });
    lab.engine.refresh().await;
    lab.engine.reconnect().await;
    let snapshot = lab.engine.snapshot();
    assert!(!snapshot.health.obs);
    assert_eq!((snapshot.state, snapshot.log[0].level), (AppState::Idle, LogLevel::Error));

    lab.system.simulate(SimulatorChange::ObsConnected { on: true });
    lab.engine.reconnect().await;
    assert!(lab.engine.snapshot().health.obs);
}

#[tokio::test(start_paused = true)]
async fn without_the_timer_settings_no_button_moves_a_window() {
    let mut config = Config::simulated();
    config.timer.program.clear();
    for (mode, action) in [(Mode::Idle, Action::PutSpeaker), (Mode::Idle, Action::Restore)] {
        let lab = Lab::with_config(config.clone());
        lab.go_to(mode).await;
        lab.run(action).await;
        assert!(matches!(lab.state(), AppState::Error { message, .. } if message.contains("timer")));
        assert!(lab.system.take_changes().is_empty());
    }
    let items = Lab::with_config(config).engine.check_system().await;
    let timer = items.iter().find(|item| item.label == "Timer").unwrap();
    assert_eq!(timer.status, CheckStatus::Problem);
}

#[tokio::test(start_paused = true)]
async fn the_system_check_notices_that_the_timer_program_is_another_one() {
    let mut config = Config::simulated();
    config.timer.program = "Viejo".into();
    let items = Lab::with_config(config).engine.check_system().await;
    let timer = items.iter().find(|item| item.label == "Timer").unwrap();
    assert!(timer.status == CheckStatus::Problem && timer.detail.contains("Viejo"));
}

#[tokio::test(start_paused = true)]
async fn windows_can_be_tested_one_by_one_in_the_trial_app() {
    use crate::config::WindowRole::{JwMedia, ZoomMain};
    use window_test::WindowTest::{MoveToTv, PutBack, Raise};

    let lab = Lab::with_zoom_by_hand();
    let before = lab.system.main_zoom_placement();
    assert!(lab.engine.test_window(ZoomMain, PutBack).await.is_err(), "nothing was moved yet");
    for test in [MoveToTv, MoveToTv, Raise] {
        lab.engine.test_window(ZoomMain, test).await.unwrap();
        assert_eq!(lab.engine.shown_on_tv().await, Ok(Some(ZOOM.into())));
    }
    lab.engine.test_window(ZoomMain, PutBack).await.unwrap();
    assert_eq!(lab.system.main_zoom_placement(), before);
    lab.engine.test_window(JwMedia, Raise).await.unwrap();
    lab.assert_normal();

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

fn errors(lab: &Lab) -> usize {
    lab.engine.snapshot().log.iter().filter(|entry| entry.level == LogLevel::Error).count()
}

#[tokio::test(start_paused = true)]
async fn the_second_zoom_window_keeps_its_title() {
    let lab = Lab::new();
    lab.engine.refresh().await;
    let entry = lab.engine.snapshot().log[0].clone();
    assert!(entry.text.contains(SPEAKER_RENAMED) && entry.level == LogLevel::Ok, "{entry:?}");
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 1, "only when it is needed");

    // The buttons find it with the new title, and Zoom may open it again with the old one.
    lab.run(Action::PutSpeaker).await;
    assert_eq!(lab.on_tv(), SPEAKER_RENAMED);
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
        let lab = Lab::new();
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
        let lab = Lab::with_config(config);
        lab.engine.refresh().await;
        assert_eq!(renames(&lab), 0, "{case}");
        let problem = title_problem(&lab);
        assert_eq!(problem.is_some(), expected.is_some(), "{case}: {problem:?}");
        assert!(problem.unwrap_or_default().contains(expected.unwrap_or_default()), "{case}");
        let items = lab.engine.check_system().await;
        let second = items.iter().find(|item| item.label == "Segunda ventana de Zoom").unwrap();
        assert_eq!(second.status, CheckStatus::Problem, "{case}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_title_waits_until_a_sequence_ends() {
    let lab = Lab::new();
    let refresh = async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        assert!(lab.engine.snapshot().running.is_some());
        lab.engine.refresh().await;
        lab.engine.check_system().await;
    };
    tokio::join!(lab.run(Action::PutSpeaker), refresh);
    assert_eq!(renames(&lab), 0);
    lab.engine.refresh().await;
    assert_eq!(renames(&lab), 1);
}

#[tokio::test(start_paused = true)]
async fn the_system_check_looks_at_both_zoom_windows() {
    let lab = Lab::new();
    let check = async |label: &str| {
        let items = lab.engine.check_system().await;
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

    fn apply(&self, config: &ShortcutConfig) -> Vec<String> {
        self.applied.lock().unwrap().push(config.clone());
        if config.show_image == "F1" {
            vec!["La tecla F1 no funciona.".into()]
        } else {
            vec![]
        }
    }
}

#[tokio::test(start_paused = true)]
async fn shortcuts_change_when_the_settings_are_saved() {
    let shortcuts = Arc::new(FakeShortcuts::default());
    let system = MockSystem::new(Duration::ZERO);
    let platform = Platform { shortcuts: Some(shortcuts.clone()), ..system.platform() };
    let engine = Engine::new(platform, &test_dir(), Config::simulated(), |_| {});

    // A key that is taken is explained, and the app works the same.
    engine.connect().await;
    let snapshot = engine.snapshot();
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
}
