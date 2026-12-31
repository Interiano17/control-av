mod assignments;
mod backup;
mod checks;
mod commands;
mod config;
mod events;
mod log_file;
mod machine;
mod names;
mod platform;
mod session;
mod storage;
mod updater;

use std::sync::Arc;
use std::time::Duration;

use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_specta::{collect_commands, collect_events, Builder, Event};

use config::Config;
use events::{ShortcutRejected, SnapshotChanged, SystemCheckChanged};
use machine::runner::{Closing, Engine};
use platform::mock::MockSystem;
use updater::GithubUpdater;

const REFRESH_INTERVAL: Duration = Duration::from_secs(2);
const SIMULATED_DELAY: Duration = Duration::from_millis(450);

fn ipc() -> Builder<tauri::Wry> {
    Builder::new()
        .commands(collect_commands![
            commands::get_snapshot,
            commands::run_action,
            commands::confirm_zoom_task,
            commands::prepare_assignment,
            commands::choose_participant,
            commands::save_assignment,
            commands::remove_assignment,
            commands::check_system,
            commands::get_report,
            commands::get_config,
            commands::save_config,
            commands::export_config,
            commands::read_backup,
            commands::list_scenes,
            commands::list_scene_sources,
            commands::open_projector,
            commands::answer_close,
            commands::list_displays,
            commands::list_windows,
            commands::test_window,
            commands::shown_on_tv,
            commands::read_zoom,
            commands::test_zoom,
            commands::install_update,
            commands::dismiss_update,
            commands::get_simulator,
            commands::change_simulator,
        ])
        .events(collect_events![SnapshotChanged, SystemCheckChanged, ShortcutRejected])
        .disable_serde_phases()
        .mocks()
}

/// Opening the app again brings the one already open to the front.
fn show_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    log_file::note_panics();
    let ipc = ipc();
    tauri::Builder::default()
        // Goes first, so a second copy closes before it reads or changes anything. The trial app has
        // another identifier and does not count as a copy.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main_window(app)))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(ipc.invoke_handler())
        .on_window_event(|window, event| {
            // An action in progress ends first, and with the projector open the volunteer decides.
            // `answer_close` closes the app afterwards.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let (app, engine) = (window.app_handle().clone(), window.state::<Arc<Engine>>().inner().clone());
                tauri::async_runtime::spawn(async move {
                    if engine.request_close().await == Closing::Now {
                        app.exit(0);
                    }
                });
            }
        })
        .setup(move |app| {
            ipc.mount_events(app)?;

            // `real-equipment` in an installed app is only for the trial one.
            let published = !cfg!(debug_assertions);
            let trial = cfg!(feature = "real-equipment");
            if published && trial && !app.config().identifier.ends_with(".trial") {
                return Err("real-equipment must be built with tauri.trial.conf.json".into());
            }

            let simulator = MockSystem::new(SIMULATED_DELAY);
            let handle = app.handle().clone();
            let mut platform = platform::assemble(&simulator);
            let sources = platform.sources;
            let dir = sources.data_dir(&app.path().app_data_dir()?);
            // Published builds update for real. In development everything is simulated.
            if published {
                platform.updater = Arc::new(GithubUpdater::new(handle.clone()));
            }
            #[cfg(feature = "real-equipment")]
            {
                app.handle().plugin(tauri_plugin_global_shortcut::Builder::new().build())?;
                platform.shortcuts = Some(Arc::new(platform::shortcuts::GlobalShortcuts::new(handle.clone())));
            }
            let engine = Engine::new(platform, &dir, Config::defaults_for(sources), move |snapshot| {
                let _ = SnapshotChanged(snapshot).emit(&handle);
            });
            let engine = Arc::new(engine);
            log_file::share(engine.log_file());
            app.manage(simulator);
            app.manage(engine.clone());

            // The trial app would find the published one and install it.
            if !trial {
                let updates = engine.clone();
                tauri::async_runtime::spawn(async move { updates.check_for_update().await });
            }
            let obs = engine.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(REFRESH_INTERVAL).await;
                    obs.reconnect().await;
                }
            });
            tauri::async_runtime::spawn(async move {
                engine.connect().await;
                loop {
                    tokio::time::sleep(REFRESH_INTERVAL).await;
                    engine.refresh().await;
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while running the application")
        .run(|app, event| {
            if let RunEvent::Exit = event {
                if let Some(engine) = app.try_state::<Arc<Engine>>() {
                    engine.close_log();
                }
            }
        });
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
