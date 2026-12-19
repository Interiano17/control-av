//! Commands the interface can call. They only pass the request to the engine.

use std::sync::Arc;

use tauri::State;

use crate::checks::CheckItem;
use crate::config::Config;
use crate::machine::runner::{DisplayList, Engine, Snapshot};
use crate::machine::state::Action;
use crate::platform::mock::{MockSystem, SimulatorChange, SimulatorState};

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

#[tauri::command]
pub async fn check_system(engine: EngineState<'_>) -> Result<Vec<CheckItem>, String> {
    Ok(engine.check_system().await)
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
    Ok(engine.scenes().await)
}

#[tauri::command]
pub async fn list_displays(engine: EngineState<'_>) -> Result<DisplayList, String> {
    engine.displays().await
}

#[tauri::command]
pub async fn install_update(engine: EngineState<'_>) -> Result<(), String> {
    engine.install_update().await
}

#[tauri::command]
pub fn dismiss_update(engine: EngineState<'_>) {
    engine.dismiss_update();
}

/// `None` outside development builds, which hides the simulator panel.
#[tauri::command]
pub fn get_simulator(simulator: Simulator<'_>) -> Option<SimulatorState> {
    cfg!(debug_assertions).then(|| simulator.simulator_state())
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
