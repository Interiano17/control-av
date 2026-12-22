//! Invented menus with the shape of the ones read on the laptops in `docs/diagnostico/`.

use super::*;
use crate::platform::zoom_panel::tests::real_trees;

fn item(name: &str, enabled: bool) -> Node {
    Node { kind: Kind::MenuItem, name: name.into(), enabled, children: vec![] }
}

/// The window of the menu, with the panes that Zoom puts around the options.
fn menu(options: &[&str]) -> Node {
    let total = options.len();
    let items = options
        .iter()
        .enumerate()
        // Zoom reads its separators as disabled options called "5 of 12".
        .map(
            |(index, name)| {
                if name.is_empty() {
                    item(&format!("{} of {total}", index + 1), false)
                } else {
                    item(name, true)
                }
            },
        )
        .collect();
    let pane = |children| Node { kind: Kind::Other, name: String::new(), enabled: true, children };
    pane(vec![pane(vec![pane(items)])])
}

const PIN: [&str; 2] = ["Anclar en la primera pantalla", "Reemplazar anclaje en la segunda pantalla"];
const HOST: [&str; 7] =
    ["", "Hacer anfitrión", "Convertir en coanfitrión", "Cambiar nombre", "", "Poner en la sala de espera", "Quitar"];

/// Another participant's menu, with these spotlight options.
fn others_menu(spotlight: &[&str]) -> Node {
    let options: Vec<&str> = PIN.iter().chain(spotlight).chain(&HOST).chain(&["Informar..."]).copied().collect();
    menu(&options)
}

/// Nobody is spotlighted.
fn nobody() -> Node {
    others_menu(&["Destacar para todos"])
}

/// Somebody else is spotlighted.
fn somebody_else() -> Node {
    others_menu(&["Añadir destacado", "Reemplazar destacado"])
}

/// This person is spotlighted.
fn this_one() -> Node {
    others_menu(&["Quitar destacado"])
}

fn texts() -> ZoomConfig {
    ZoomConfig::default()
}

fn ana(video_on: bool) -> Participant {
    Participant { id: "ana".into(), name: "Ana".into(), me: false, video_on, doubt: None }
}

fn choice(menu: &Node, action: MenuAction) -> Result<Option<String>> {
    choose(menu, action, &texts(), &ana(true))
}

#[test]
fn the_menu_says_whether_the_person_is_spotlighted() {
    assert_eq!(spotlight_state(&nobody(), &texts()), Some(false));
    assert_eq!(spotlight_state(&somebody_else(), &texts()), Some(false));
    assert_eq!(spotlight_state(&this_one(), &texts()), Some(true));
    // The own row has a shorter menu.
    let own = menu(&[PIN[0], PIN[1], "Destacar para todos", "Cambiar nombre"]);
    assert_eq!(spotlight_state(&own, &texts()), Some(false));
}

#[test]
fn a_menu_without_spotlight_options_is_only_expected_with_the_camera_off() {
    let without = others_menu(&[]);
    assert_eq!(spotlight_state(&without, &texts()), None);
    // With the camera on, the texts must be wrong.
    let error = spotlighted(&without, &texts(), &ana(true)).unwrap_err().to_string();
    assert!(error.contains("Ana") && error.contains("Configuración"), "{error}");
    for action in [MenuAction::Spotlight, MenuAction::AddSpotlight, MenuAction::RemoveSpotlight] {
        assert!(choice(&without, action).is_err(), "{action:?}");
    }

    // With the camera off, Zoom offers nothing, and without «Quitar destacado» there is no spotlight.
    let off = ana(false);
    assert!(!spotlighted(&without, &texts(), &off).unwrap());
    assert_eq!(choose(&without, MenuAction::RemoveSpotlight, &texts(), &off).unwrap(), None);
    for action in [MenuAction::Spotlight, MenuAction::AddSpotlight] {
        let error = choose(&without, action, &texts(), &off).unwrap_err();
        assert_eq!(error, PlatformError::CameraOff("Ana".into()));
    }
    // A spotlight that stayed is still removed.
    let kept = choose(&this_one(), MenuAction::RemoveSpotlight, &texts(), &off).unwrap();
    assert_eq!(kept.as_deref(), Some("Quitar destacado"));
}

#[test]
fn spotlighting_replaces_whoever_was_there() {
    assert_eq!(choice(&nobody(), MenuAction::Spotlight).unwrap().as_deref(), Some("Destacar para todos"));
    assert_eq!(choice(&somebody_else(), MenuAction::Spotlight).unwrap().as_deref(), Some("Reemplazar destacado"));
    assert_eq!(choice(&this_one(), MenuAction::Spotlight).unwrap(), None, "already done");
}

#[test]
fn adding_needs_somebody_already_spotlighted() {
    assert_eq!(choice(&somebody_else(), MenuAction::AddSpotlight).unwrap().as_deref(), Some("Añadir destacado"));
    assert_eq!(choice(&this_one(), MenuAction::AddSpotlight).unwrap(), None);
    let error = choice(&nobody(), MenuAction::AddSpotlight).unwrap_err().to_string();
    assert!(error.contains("«Añadir destacado»"), "{error}");
}

#[test]
fn removing_never_chooses_quitar() {
    assert_eq!(choice(&this_one(), MenuAction::RemoveSpotlight).unwrap().as_deref(), Some("Quitar destacado"));
    // "Quitar" is there, and it would take the person out of the meeting.
    assert_eq!(choice(&nobody(), MenuAction::RemoveSpotlight).unwrap(), None);
    assert_eq!(choice(&somebody_else(), MenuAction::RemoveSpotlight).unwrap(), None);

    // A text that is only a part of an option matches nothing.
    let mut part = texts();
    part.remove_spotlight = "Quitar destacad".into();
    let spotlighted = this_one();
    let options = options(&spotlighted);
    assert!(pick(&options, "Quitar destacad").is_err());
    assert!(choose(&this_one(), MenuAction::RemoveSpotlight, &part, &ana(true)).is_err());
    assert!(pick(&options, " Quitar destacado ").is_ok_and(|index| options[index].0 == "Quitar destacado"));

    // "Quitar" written in Settings by mistake: it is part of «Quitar destacado», so it is refused.
    let error = pick(&options, "Quitar").unwrap_err().to_string();
    assert!(error.contains("parte de «Quitar destacado»"), "{error}");
    let mistake = ZoomConfig { remove_spotlight: "Quitar".into(), ..texts() };
    assert!(choose(&this_one(), MenuAction::RemoveSpotlight, &mistake, &ana(true)).is_err());
    // Without «Quitar destacado» in the menu, "Quitar" alone is still never taken for it.
    assert_eq!(choose(&nobody(), MenuAction::RemoveSpotlight, &texts(), &ana(true)).unwrap(), None);
}

#[test]
fn an_option_is_chosen_only_if_enabled_and_alone() {
    let mut disabled = this_one();
    disabled.children[0].children[0].children[2].enabled = false;
    let error = choice(&disabled, MenuAction::RemoveSpotlight).unwrap_err().to_string();
    assert!(error.contains("deshabilitada"), "{error}");

    let twice = others_menu(&["Quitar destacado", "Quitar destacado"]);
    let error = choice(&twice, MenuAction::RemoveSpotlight).unwrap_err().to_string();
    assert!(error.contains("2 opciones"), "{error}");

    let both = others_menu(&["Destacar para todos", "Reemplazar destacado"]);
    let error = choice(&both, MenuAction::Spotlight).unwrap_err().to_string();
    assert!(error.contains("a la vez"), "{error}");
}

#[test]
fn nothing_is_chosen_if_msaa_sees_another_menu() {
    let menu = nobody();
    let read = options(&menu);
    assert!(same_options(&read, &read).is_ok());

    // Zoom adds spaces around some names: they are not a difference.
    let spaced: Vec<String> = read.iter().map(|(name, _)| format!(" {name} ")).collect();
    let spaced: Vec<(&str, bool)> = spaced.iter().zip(&read).map(|(name, (_, on))| (name.as_str(), *on)).collect();
    assert!(same_options(&read, &spaced).is_ok());

    // One option fewer: the index of «Destacar para todos» could be «Quitar» in the other list.
    let fewer = &read[1..];
    let error = same_options(&read, fewer).unwrap_err().to_string();
    assert!(error.contains("no eligió nada"), "{error}");

    let mut swapped = read.clone();
    swapped.swap(2, 9);
    assert!(same_options(&read, &swapped).is_err(), "same options, another order");

    let mut disabled = read.clone();
    disabled[2].1 = false;
    assert!(same_options(&read, &disabled).is_err(), "enabled in one, not in the other");

    assert!(same_options(&read, &[]).is_err(), "MSAA sees nothing");
}

#[test]
fn separators_and_case_are_not_options() {
    let menu = nobody();
    let options = options(&menu);
    assert!(options.iter().any(|(name, enabled)| *name == "4 of 11" && !enabled));
    assert!(pick(&options, "4 of 11").is_err(), "disabled");
    assert!(pick(&options, "destacar para todos").is_err(), "the whole text, as Zoom writes it");
}

#[test]
fn the_texts_come_from_the_settings() {
    let english = ZoomConfig {
        spotlight: "Spotlight for everyone".into(),
        replace_spotlight: "Replace spotlight".into(),
        add_spotlight: "Add spotlight".into(),
        remove_spotlight: "Remove spotlight".into(),
        ..texts()
    };
    let menu = menu(&["Pin", "Spotlight for everyone", "Remove"]);
    assert_eq!(spotlight_state(&menu, &english), Some(false));
    let chosen = choose(&menu, MenuAction::Spotlight, &english, &ana(true)).unwrap();
    assert_eq!(chosen.as_deref(), Some("Spotlight for everyone"));
    assert_eq!(spotlight_state(&menu, &texts()), None, "the Spanish texts are not in it");
}

/// Only where `docs/diagnostico/` is.
#[test]
fn the_real_menus_read_on_the_laptops_follow_the_rules() {
    let all = [&texts().spotlight, &texts().replace_spotlight, &texts().add_spotlight, &texts().remove_spotlight];
    for (file, menu) in real_trees("WCN_ModelessWnd") {
        let state = spotlight_state(&menu, &texts());
        println!("{file}: {} opciones, destacado: {state:?}", options(&menu).len());
        assert!(state.is_some(), "{file}");
        for action in [MenuAction::Spotlight, MenuAction::AddSpotlight, MenuAction::RemoveSpotlight] {
            if let Ok(Some(text)) = choose(&menu, action, &texts(), &ana(true)) {
                assert!(all.iter().any(|known| **known == text), "{file}: {text}");
            }
        }
    }
}
