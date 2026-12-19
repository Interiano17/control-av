mod assignments;
mod checks;
mod commands;
mod config;
mod events;
mod machine;
mod names;
mod platform;
mod storage;
mod updater;

use std::sync::Arc;
use std::time::Duration;

use tauri::Manager;
use tauri_specta::{collect_commands, collect_events, Builder, Event};

use config::Config;
use events::SnapshotChanged;
use machine::runner::Engine;
use platform::mock::MockSystem;
use updater::GithubUpdater;

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const SIMULATED_DELAY: Duration = Duration::from_millis(450);

fn ipc() -> Builder<tauri::Wry> {
    Builder::new()
        .commands(collect_commands![
            commands::get_snapshot,
            commands::run_action,
            commands::prepare_assignment,
            commands::choose_participant,
            commands::save_assignment,
            commands::remove_assignment,
            commands::check_system,
            commands::get_config,
            commands::save_config,
            commands::list_scenes,
            commands::install_update,
            commands::dismiss_update,
            commands::get_simulator,
            commands::change_simulator,
        ])
        .events(collect_events![SnapshotChanged])
        .disable_serde_phases()
        .mocks()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let ipc = ipc();
    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(ipc.invoke_handler())
        .setup(move |app| {
            ipc.mount_events(app)?;

            // Simulated settings live in their own folder, so they never mix with the real ones.
            let dir = app.path().app_data_dir()?.join("simulated");
            let simulator = MockSystem::new(SIMULATED_DELAY);
            let handle = app.handle().clone();
            // Published builds update for real. In development everything is simulated.
            let published = !cfg!(debug_assertions);
            let mut platform = simulator.platform();
            if published {
                platform.updater = Arc::new(GithubUpdater::new(handle.clone()));
            }
            let mut engine = Engine::new(platform, &dir, Config::simulated(), true, move |snapshot| {
                let _ = SnapshotChanged(snapshot).emit(&handle);
            });
            // Remove this once `ZoomController` is real, so a meeting blocks the installation.
            if published {
                engine = engine.ignoring_meeting();
            }
            let engine = Arc::new(engine);
            app.manage(simulator);
            app.manage(engine.clone());

            let updates = engine.clone();
            tauri::async_runtime::spawn(async move { updates.check_for_update().await });
            tauri::async_runtime::spawn(async move {
                engine.connect().await;
                loop {
                    tokio::time::sleep(REFRESH_INTERVAL).await;
                    engine.refresh().await;
                }
            });
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the application");
}

#[cfg(test)]
mod tests {
    use std::{env, fs, path::Path};

    /// Fails when the generated types are out of date. `npm run bindings` updates them.
    #[test]
    fn bindings_match_the_rust_types() {
        let generated = crate::storage::test_dir().join("bindings.ts");
        super::ipc().export(specta_typescript::Typescript::default(), &generated).unwrap();
        let generated = fs::read_to_string(generated).unwrap();

        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/lib/bindings.ts");
        if env::var_os("UPDATE_BINDINGS").is_some() {
            fs::write(&path, &generated).unwrap();
        }
        let current = fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
        assert!(current == generated, "src/lib/bindings.ts is out of date: run `npm run bindings`");
    }
}
