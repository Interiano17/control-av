//! Global shortcuts. They press the same buttons, through the same engine, with the same rules.

use std::sync::Arc;

use tauri::{AppHandle, Manager};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Modifiers, Shortcut, ShortcutState};
use tauri_specta::Event;

use super::{AppliedShortcuts, ShortcutKey, Shortcuts};
use crate::config::ShortcutConfig;
use crate::events::ShortcutRejected;
use crate::log_file;
use crate::machine::runner::Engine;
use crate::machine::state::Action;

const FUNCTION_KEYS: [Code; 24] = [
    Code::F1,
    Code::F2,
    Code::F3,
    Code::F4,
    Code::F5,
    Code::F6,
    Code::F7,
    Code::F8,
    Code::F9,
    Code::F10,
    Code::F11,
    Code::F12,
    Code::F13,
    Code::F14,
    Code::F15,
    Code::F16,
    Code::F17,
    Code::F18,
    Code::F19,
    Code::F20,
    Code::F21,
    Code::F22,
    Code::F23,
    Code::F24,
];

struct Key {
    action: Action,
    /// As it was written in Settings.
    text: String,
    shortcut: Shortcut,
}

fn parse(action: Action, text: &str) -> Result<Key, String> {
    let shortcut: Shortcut = text.parse().map_err(|_| {
        format!("«{text}» no es una tecla válida para «{}». Escribe, por ejemplo, F1 o Ctrl+F1.", action.label())
    })?;
    // Otherwise nobody could type that letter, or use Enter, while the app is open.
    let with_modifier = shortcut.mods.intersects(Modifiers::CONTROL | Modifiers::ALT | Modifiers::SUPER);
    if !with_modifier && !FUNCTION_KEYS.contains(&shortcut.key) {
        return Err(format!(
            "«{text}» dejaría de funcionar en todos los programas. Para «{}» usa una tecla de F1 a F24, o agrega Ctrl o Alt.",
            action.label()
        ));
    }
    Ok(Key { action, text: text.into(), shortcut })
}

/// The keys that can be used, and what is wrong with the others.
fn read(config: &ShortcutConfig) -> (Vec<Key>, Vec<String>) {
    let mut keys: Vec<Key> = vec![];
    let mut problems = vec![];
    for (action, text) in [
        (Action::PutSpeaker, &config.put_speaker),
        (Action::ShowImage, &config.show_image),
        (Action::HideImage, &config.hide_image),
        (Action::StartAssignment, &config.start_assignment),
        (Action::EndAssignment, &config.end_assignment),
        (Action::Restore, &config.restore),
    ] {
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        match parse(action, text) {
            Ok(key) => match keys.iter().find(|other| other.shortcut == key.shortcut) {
                Some(other) => problems.push(format!(
                    "La tecla {text} está repetida: «{}» y «{}».",
                    other.action.label(),
                    action.label()
                )),
                None => keys.push(key),
            },
            Err(problem) => problems.push(problem),
        }
    }
    (keys, problems)
}

/// Replaces the keys in use. If the old ones could not be released, the new ones are tried anyway.
fn replace_all(
    config: &ShortcutConfig,
    release: impl FnOnce() -> bool,
    register: impl FnMut(&Key) -> bool,
) -> AppliedShortcuts {
    let released = release();
    let mut applied = register_all(config, register);
    if !released {
        let kept = "No se pudieron soltar las teclas anteriores, y pueden seguir funcionando. Cierra la app y vuelve a abrirla.";
        applied.problems.insert(0, kept.into());
    }
    applied
}

/// Registers each key on its own, so one that fails does not stop the others.
fn register_all(config: &ShortcutConfig, mut register: impl FnMut(&Key) -> bool) -> AppliedShortcuts {
    let (keys, mut problems) = read(config);
    let mut working = vec![];
    for key in keys {
        if register(&key) {
            working.push(ShortcutKey { action: key.action, key: key.text });
        } else {
            problems.push(format!(
                "La tecla {} no funciona para «{}»: seguramente la usa otro programa. Ciérralo y guarda otra vez la configuración, o elige otra tecla.",
                key.text,
                key.action.label()
            ));
        }
    }
    AppliedShortcuts { working, problems }
}

pub struct GlobalShortcuts {
    app: AppHandle,
}

impl GlobalShortcuts {
    pub fn new(app: AppHandle) -> Self {
        Self { app }
    }

    fn release(&self) -> bool {
        let released = self.app.global_shortcut().unregister_all();
        if let Err(error) = &released {
            log_file::detail(&format!("shortcuts: {error}"));
        }
        released.is_ok()
    }

    fn register(&self, key: &Key) -> bool {
        let action = key.action;
        let registered = self.app.global_shortcut().on_shortcut(key.shortcut, move |app, _, event| {
            // It arrives once while the key is held: the plugin asks Windows not to repeat it.
            if event.state == ShortcutState::Pressed {
                press(app.clone(), action);
            }
        });
        if let Err(error) = &registered {
            log_file::detail(&format!("shortcuts: {}: {error}", key.text));
        }
        registered.is_ok()
    }
}

/// Runs outside the main thread, which has to keep drawing the window.
fn press(app: AppHandle, action: Action) {
    let engine = app.state::<Arc<Engine>>().inner().clone();
    tauri::async_runtime::spawn(async move {
        if let Err(message) = engine.run(action).await {
            let _ = ShortcutRejected(message).emit(&app);
        }
    });
}

impl Shortcuts for GlobalShortcuts {
    fn check(&self, config: &ShortcutConfig) -> Result<(), String> {
        let (_, problems) = read(config);
        if problems.is_empty() {
            Ok(())
        } else {
            Err(problems.join(" "))
        }
    }

    fn apply(&self, config: &ShortcutConfig) -> AppliedShortcuts {
        replace_all(config, || self.release(), |key| self.register(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(show: &str, hide: &str, start: &str, end: &str) -> ShortcutConfig {
        ShortcutConfig {
            show_image: show.into(),
            hide_image: hide.into(),
            start_assignment: start.into(),
            end_assignment: end.into(),
            ..Default::default()
        }
    }

    /// What ends up working, and the problems, when other programs already use some keys.
    fn apply(config: &ShortcutConfig, taken: &[&str]) -> (Vec<(Action, String)>, Vec<String>) {
        let applied = register_all(config, |key| !taken.contains(&key.text.as_str()));
        (applied.working.into_iter().map(|ShortcutKey { action, key }| (action, key)).collect(), applied.problems)
    }

    #[test]
    fn each_key_presses_its_button() {
        let (registered, problems) = apply(&ShortcutConfig::default(), &[]);
        let expected = [
            (Action::ShowImage, "F1"),
            (Action::HideImage, "F2"),
            (Action::StartAssignment, "F3"),
            (Action::EndAssignment, "F4"),
        ];
        assert_eq!(registered, expected.map(|(action, key)| (action, key.to_string())));
        assert!(problems.is_empty());

        let all = ShortcutConfig { put_speaker: "F5".into(), restore: "Ctrl+F6".into(), ..Default::default() };
        let (registered, problems) = apply(&all, &[]);
        assert_eq!(registered.first(), Some(&(Action::PutSpeaker, "F5".into())));
        assert_eq!(registered.last(), Some(&(Action::Restore, "Ctrl+F6".into())));
        assert!(registered.len() == 6 && problems.is_empty());
    }

    #[test]
    fn an_empty_key_means_no_shortcut() {
        let (registered, problems) = apply(&keys("", "  ", "", " F5 "), &[]);
        assert_eq!(registered, [(Action::EndAssignment, "F5".into())]);
        assert!(problems.is_empty());
    }

    #[test]
    fn repeated_keys_are_rejected_even_if_written_differently() {
        for (first, second) in [("F1", "f1"), ("Ctrl+Alt+1", "alt + control + Digit1")] {
            let (_, problems) = read(&keys(first, second, "", ""));
            assert_eq!(problems.len(), 1);
            assert!(problems[0].contains("Mostrar imagen") && problems[0].contains("Quitar imagen"));
        }
        assert!(read(&keys("F1", "Ctrl+F1", "Shift+F1", "Alt+F1")).1.is_empty());
    }

    #[test]
    fn keys_that_do_not_exist_or_are_needed_to_type_are_rejected() {
        for text in ["F25", "hola", "Ctrl", "Ctrl+", "F1+Ctrl", "Ctrl+A+B", "A", "Shift+A", "Enter", "1"] {
            let (accepted, problems) = read(&keys(text, "", "", ""));
            assert!(accepted.is_empty() && problems.len() == 1, "{text}");
            assert!(problems[0].contains(text) && problems[0].contains("Mostrar imagen"), "{text}");
        }
        for text in ["F24", "Shift+F1", "Ctrl+A", "ctrl+alt+1", "Alt+Enter"] {
            assert!(read(&keys(text, "", "", "")).1.is_empty(), "{text}");
        }
    }

    #[test]
    fn old_keys_that_were_not_released_are_a_problem_too() {
        let config = ShortcutConfig::default();
        assert!(replace_all(&config, || true, |_| true).problems.is_empty());
        let mut tried = vec![];
        let AppliedShortcuts { working, problems } = replace_all(
            &config,
            || false,
            |key| {
                tried.push(key.text.clone());
                key.text != "F2"
            },
        );
        assert_eq!(tried, ["F1", "F2", "F3", "F4"], "the new ones are tried anyway");
        assert_eq!(working.iter().map(|key| key.key.as_str()).collect::<Vec<_>>(), ["F1", "F3", "F4"]);
        assert_eq!(problems.len(), 2);
        assert_eq!(
            problems[0],
            "No se pudieron soltar las teclas anteriores, y pueden seguir funcionando. Cierra la app y vuelve a abrirla."
        );
    }

    #[test]
    fn a_key_that_fails_does_not_stop_the_others() {
        let (registered, problems) = apply(&keys("F1", "hola", "F3", "F4"), &["F1"]);
        assert_eq!(registered.iter().map(|(_, key)| key.as_str()).collect::<Vec<_>>(), ["F3", "F4"]);
        assert_eq!(problems.len(), 2);
        assert!(problems.iter().any(|problem| problem.contains("F1") && problem.contains("otro programa")));
    }
}
