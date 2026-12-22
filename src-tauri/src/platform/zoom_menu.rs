//! The menu of a participant in Zoom: whether it says that the person is spotlighted, and which
//! option the app chooses. The real menu is read with UI Automation into a `Node` tree; these rules,
//! tested with invented menus, decide what it means.
//!
//! An option is chosen only by its whole text, enabled, and when it is the only one with that text.
//! Never by a part: "Quitar" takes the person out of the meeting.

// Only the real Zoom reads a menu. Elsewhere the rules are still built, to be tested.
#![cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]

use crate::config::ZoomConfig;
use crate::platform::zoom_panel::{Kind, Node};
use crate::platform::{Participant, PlatformError, Result};

/// What the app does to one person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuAction {
    /// The only spotlight, replacing any other.
    Spotlight,
    /// One more spotlight.
    AddSpotlight,
    RemoveSpotlight,
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

/// The options of a menu, in order, with whether each one is enabled. Separators are disabled.
pub fn options(menu: &Node) -> Vec<(&str, bool)> {
    fn collect<'a>(node: &'a Node, found: &mut Vec<(&'a str, bool)>) {
        if node.kind == Kind::MenuItem {
            found.push((node.name.as_str(), node.enabled));
        }
        for child in &node.children {
            collect(child, found);
        }
    }
    let mut found = Vec::new();
    collect(menu, &mut found);
    found
}

fn is(option: &str, text: &str) -> bool {
    let text = text.trim();
    !text.is_empty() && option.trim() == text
}

fn offers(options: &[(&str, bool)], text: &str) -> bool {
    options.iter().any(|(option, _)| is(option, text))
}

/// Zoom refuses Invoke on its menu options, so the option is chosen with the default action of
/// MSAA, the older accessibility interface. MSAA has its own list of the options: it must be the
/// same as the one UI Automation read, in the same order, or the app could choose another option
/// than the one it checked. Then nothing is chosen.
pub fn same_options(read: &[(&str, bool)], msaa: &[(&str, bool)]) -> Result<()> {
    let same = read.len() == msaa.len()
        && read.iter().zip(msaa).all(|((name, enabled), (other_name, other_enabled))| {
            name.trim() == other_name.trim() && enabled == other_enabled
        });
    if same {
        return Ok(());
    }
    let list = |options: &[(&str, bool)]| {
        options.iter().map(|(name, _)| format!("«{}»", name.trim())).collect::<Vec<_>>().join(", ")
    };
    Err(other(format!(
        "Las dos formas de leer el menú de Zoom no coinciden, y la app no eligió nada. UI Automation ve {} y MSAA ve {}.",
        list(read),
        list(msaa)
    )))
}

/// Which option has exactly this text: the only one, and enabled. The real menu is checked again
/// with this right before choosing.
///
/// It also refuses a text that is part of another option, whatever the language: with "Quitar"
/// written in Settings instead of "Quitar destacado", it would take the person out of the meeting.
pub fn pick(options: &[(&str, bool)], text: &str) -> Result<usize> {
    let found: Vec<usize> = (0..options.len()).filter(|index| is(options[*index].0, text)).collect();
    let lower = text.trim().to_lowercase();
    let longer = options
        .iter()
        .map(|(option, _)| option.trim())
        .find(|option| option.to_lowercase() != lower && option.to_lowercase().contains(&lower));
    if let (Some(longer), [_]) = (longer, found.as_slice()) {
        return Err(other(format!(
            "La opción «{}» es parte de «{longer}» en el menú de Zoom, y la app nunca elige por parte del texto. Revisa los textos de Zoom en Configuración.",
            text.trim()
        )));
    }
    match found.as_slice() {
        [index] if options[*index].1 => Ok(*index),
        [_] => Err(other(format!("La opción «{}» del menú de Zoom está deshabilitada.", text.trim()))),
        [] => Err(other(format!("El menú de Zoom no tiene la opción «{}».", text.trim()))),
        several => Err(other(format!(
            "El menú de Zoom tiene {} opciones «{}», y la app no sabe cuál elegir.",
            several.len(),
            text.trim()
        ))),
    }
}

/// `Some(true)` if the menu offers to remove the spotlight, `Some(false)` if it offers to give one,
/// and `None` if it says nothing about spotlights.
pub fn spotlight_state(menu: &Node, texts: &ZoomConfig) -> Option<bool> {
    let options = options(menu);
    if offers(&options, &texts.remove_spotlight) {
        return Some(true);
    }
    let gives = [&texts.spotlight, &texts.replace_spotlight, &texts.add_spotlight];
    gives.iter().any(|text| offers(&options, text)).then_some(false)
}

/// Whether the person is spotlighted, according to the menu: whether it offers to remove the
/// spotlight. A menu without any spotlight option is only expected with the camera off, which the
/// panel said without doubt; with the camera on, the texts in Settings must be wrong.
pub fn spotlighted(menu: &Node, texts: &ZoomConfig, person: &Participant) -> Result<bool> {
    match spotlight_state(menu, texts) {
        Some(spotlighted) => Ok(spotlighted),
        None if !person.video_on => Ok(false),
        None => Err(other(format!(
            "El menú de Zoom de {} no tiene «{}», «{}», «{}» ni «{}», y su cámara está encendida. Revisa esos textos en Configuración.",
            person.name,
            texts.spotlight.trim(),
            texts.replace_spotlight.trim(),
            texts.add_spotlight.trim(),
            texts.remove_spotlight.trim()
        ))),
    }
}

/// The exact text of the option to choose for the person, or `None` if it is already done.
pub fn choose(menu: &Node, action: MenuAction, texts: &ZoomConfig, person: &Participant) -> Result<Option<String>> {
    let spotlighted = spotlighted(menu, texts, person)?;
    let name = &person.name;
    if !spotlighted && action != MenuAction::RemoveSpotlight && !person.video_on {
        return Err(PlatformError::CameraOff(name.clone()));
    }
    let wanted: Vec<&str> = match (action, spotlighted) {
        (MenuAction::Spotlight | MenuAction::AddSpotlight, true) | (MenuAction::RemoveSpotlight, false) => {
            return Ok(None)
        }
        // Only one of the two is there: "Reemplazar" when somebody else is already spotlighted.
        (MenuAction::Spotlight, false) => vec![texts.spotlight.trim(), texts.replace_spotlight.trim()],
        (MenuAction::AddSpotlight, false) => vec![texts.add_spotlight.trim()],
        (MenuAction::RemoveSpotlight, true) => vec![texts.remove_spotlight.trim()],
    };
    let options = options(menu);
    let present: Vec<&str> = wanted.iter().copied().filter(|text| offers(&options, text)).collect();
    match present.as_slice() {
        [text] => pick(&options, text).map(|_| Some((*text).to_string())),
        [] => Err(other(format!("El menú de Zoom de {name} no tiene «{}».", wanted.join("» ni «")))),
        _ => Err(other(format!(
            "El menú de Zoom de {name} ofrece «{}» a la vez, y la app no sabe cuál elegir.",
            present.join("» y «")
        ))),
    }
}

#[cfg(test)]
#[path = "zoom_menu_tests.rs"]
mod tests;
