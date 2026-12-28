//! Commands the interface can call. They only pass the request to the engine.

use std::sync::Arc;

use tauri::{AppHandle, State};
use tauri_specta::Event;

use crate::checks::SystemCheck;
use crate::config::{Config, WindowRole};
use crate::events::SystemCheckChanged;
use crate::machine::runner::window_test::WindowTest;
use crate::machine::runner::zoom_test::{ZoomReading, ZoomTest};
use crate::machine::runner::{CloseAnswer, Engine, Snapshot};
use crate::machine::state::Action;
use crate::platform::mock::{MockSystem, SimulatorChange, SimulatorState};
use crate::platform::{Display, WindowInfo};

type EngineState<'a> = State<'a, Arc<Engine>>;
type Simulator<'a> = State<'a, Arc<MockSystem>>;

#[tauri::command]
pub fn get_snapshot(engine: EngineState<'_>) -> Snapshot {
    engine.snapshot()
}

#[tauri::command]
pub async fn run_action(engine: EngineState<'_>, action: Action) -> Result<(), String> {
    engine.run(action).await
}

#[tauri::command]
pub async fn prepare_assignment(engine: EngineState<'_>, names: Vec<String>) -> Result<(), String> {
    engine.prepare(&names).await
}

#[tauri::command]
pub async fn choose_participant(engine: EngineState<'_>, slot: u32, participant_id: String) -> Result<(), String> {
    engine.choose(slot as usize, participant_id).await
}

#[tauri::command]
pub fn confirm_zoom_task(engine: EngineState<'_>) {
    engine.confirm_zoom_task();
}

#[tauri::command]
pub fn save_assignment(engine: EngineState<'_>, names: Vec<String>) -> Result<(), String> {
    engine.save_assignment(&names)
}

#[tauri::command]
pub fn remove_assignment(engine: EngineState<'_>, names: Vec<String>) -> Result<(), String> {
    engine.remove_assignment(&names)
}

/// The results arrive with `SystemCheckChanged`, one by one.
#[tauri::command]
pub async fn check_system(app: AppHandle, engine: EngineState<'_>) -> Result<(), String> {
    let report = |check: &SystemCheck| {
        let _ = SystemCheckChanged(check.clone()).emit(&app);
    };
    engine.check_system(report).await
}

/// "Copiar informe", without the names of the people the app knows.
#[tauri::command]
pub fn get_report(engine: EngineState<'_>) -> String {
    engine.report()
}

#[tauri::command]
pub fn get_config(engine: EngineState<'_>) -> Config {
    engine.config()
}

#[tauri::command]
pub async fn save_config(engine: EngineState<'_>, config: Config) -> Result<(), String> {
    engine.save_config(config).await
}

#[tauri::command]
pub async fn list_scenes(engine: EngineState<'_>) -> Result<Vec<String>, String> {
    engine.scenes().await
}

#[tauri::command]
pub async fn list_scene_sources(engine: EngineState<'_>, scene: String) -> Result<Vec<String>, String> {
    engine.scene_sources(&scene).await
}

/// "Abrir proyector" in "Revisar sistema".
#[tauri::command]
pub async fn open_projector(engine: EngineState<'_>) -> Result<(), String> {
    engine.open_projector().await
}

/// The answer to "¿Cerrar el proyector y dejar JW Library en las teles?".
#[tauri::command]
pub async fn answer_close(app: AppHandle, engine: EngineState<'_>, answer: CloseAnswer) -> Result<(), String> {
    if engine.answer_close(answer).await? {
        app.exit(0);
    }
    Ok(())
}

#[tauri::command]
pub async fn list_displays(engine: EngineState<'_>) -> Result<Vec<Display>, String> {
    engine.displays().await
}

#[tauri::command]
pub async fn list_windows(engine: EngineState<'_>) -> Result<Vec<WindowInfo>, String> {
    engine.windows().await
}

/// Only in the trial app.
#[tauri::command]
pub async fn test_window(engine: EngineState<'_>, role: WindowRole, test: WindowTest) -> Result<(), String> {
    engine.test_window(role, test).await
}

/// "Probar Zoom", only in the trial app.
#[tauri::command]
pub async fn read_zoom(engine: EngineState<'_>) -> Result<ZoomReading, String> {
    engine.read_zoom().await
}

/// "Probar Zoom": one action on one person, with its check. Only in the trial app.
#[tauri::command]
pub async fn test_zoom(engine: EngineState<'_>, participant: String, test: ZoomTest) -> Result<String, String> {
    engine.test_zoom(participant, test).await
}

#[tauri::command]
pub async fn shown_on_tv(engine: EngineState<'_>) -> Result<Option<String>, String> {
    engine.shown_on_tv().await
}

#[tauri::command]
pub async fn install_update(engine: EngineState<'_>) -> Result<(), String> {
    engine.install_update().await
}

#[tauri::command]
pub fn dismiss_update(engine: EngineState<'_>) {
    engine.dismiss_update();
}

/// `None` outside development builds, or when nothing is simulated. It hides the simulator panel.
#[tauri::command]
pub fn get_simulator(engine: EngineState<'_>, simulator: Simulator<'_>) -> Option<SimulatorState> {
    let useful = cfg!(debug_assertions) && engine.snapshot().sources.any_simulated();
    useful.then(|| simulator.simulator_state())
}

#[tauri::command]
pub async fn change_simulator(
    engine: EngineState<'_>,
    simulator: Simulator<'_>,
    change: SimulatorChange,
) -> Result<(), String> {
    if !cfg!(debug_assertions) {
        return Err("El simulador solo existe en desarrollo.".into());
    }
    simulator.simulate(change);
    engine.refresh().await;
    Ok(())
}
