//! What is done on the live elements of Zoom: the menu button of a person and an option of its menu.
//! Which option is decided in `platform::zoom_menu`; here it is found again with the same rules,
//! right before choosing it with MSAA.

use std::sync::atomic::AtomicBool;

use uiautomation::core::UIElement;
use uiautomation::patterns::{UIExpandCollapsePattern, UIInvokePattern};
use uiautomation::types::{ControlType, Handle, TreeScope, UIProperty};
use uiautomation::variants::Variant;
use uiautomation::UIAutomation;

use super::msaa;
use crate::platform::zoom_menu;
use crate::platform::zoom_panel::menu_owner;
use crate::platform::zoom_thread::given_up;
use crate::platform::{PlatformError, Result};

fn failed(error: uiautomation::Error) -> PlatformError {
    PlatformError::Other(format!("Zoom no dejó usar el menú del participante: {error}"))
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

fn window(automation: &UIAutomation, id: u64, what: &str) -> Result<UIElement> {
    let handle = isize::try_from(id).map_err(|_| PlatformError::WindowNotFound(what.into()))?;
    automation.element_from_handle(Handle::from(handle)).map_err(failed)
}

/// Every element of this type inside `root`.
fn all_of(automation: &UIAutomation, root: &UIElement, kind: ControlType) -> Result<Vec<UIElement>> {
    let value = Variant::from(kind as i32);
    let condition = automation.create_property_condition(UIProperty::ControlType, value, None).map_err(failed)?;
    // Windows may give no list at all when nothing matches.
    Ok(root.find_all(TreeScope::Descendants, &condition).unwrap_or_default())
}

/// What is done to the menu button of a person.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonPress {
    /// As clicking it: opens the menu, or maybe closes it.
    Invoke,
    Collapse,
}

/// The menu button of `name` in the panel: the only one whose text is exactly the prefix and the name.
pub fn press_button(
    automation: &UIAutomation,
    panel: u64,
    prefix: &str,
    name: &str,
    press: ButtonPress,
    flag: &AtomicBool,
) -> Result<()> {
    let root = window(automation, panel, "panel de participantes")?;
    let prefix = prefix.trim();
    let mut found = Vec::new();
    for button in all_of(automation, &root, ControlType::SplitButton)? {
        given_up(flag)?;
        if menu_owner(&button.get_name().map_err(failed)?, prefix) == Some(name) {
            found.push(button);
        }
    }
    let [button] = found.as_slice() else {
        return Err(other(format!(
            "Se encontraron {} botones «{prefix} {name}» en el panel de participantes de Zoom, y debe haber uno.",
            found.len()
        )));
    };
    if !button.is_enabled().map_err(failed)? {
        return Err(other(format!("El botón «{prefix} {name}» de Zoom está deshabilitado.")));
    }
    given_up(flag)?;
    match press {
        ButtonPress::Invoke => {
            let pattern = button.get_pattern::<UIInvokePattern>().map_err(|_| {
                other(format!("El botón «{prefix} {name}» de Zoom no acepta que la app lo presione (Invoke)."))
            })?;
            pattern.invoke().map_err(failed)
        }
        ButtonPress::Collapse => {
            let pattern = button.get_pattern::<UIExpandCollapsePattern>().map_err(|_| {
                other(format!(
                    "El botón «{prefix} {name}» de Zoom no se puede contraer. Elige en Configuración otra forma de cerrar el menú."
                ))
            })?;
            pattern.collapse().map_err(failed)
        }
    }
}

/// The option with exactly this text in the menu window, checked again with `zoom_menu::pick`, and
/// chosen with MSAA: Zoom refuses Invoke on its options (see `msaa`).
pub fn press_option(automation: &UIAutomation, menu: u64, text: &str, flag: &AtomicBool) -> Result<()> {
    let root = window(automation, menu, "menú de Zoom")?;
    let mut read = Vec::new();
    for item in all_of(automation, &root, ControlType::MenuItem)? {
        read.push((item.get_name().map_err(failed)?, item.is_enabled().map_err(failed)?));
    }
    let options: Vec<(&str, bool)> = read.iter().map(|(name, enabled)| (name.as_str(), *enabled)).collect();
    let index = zoom_menu::pick(&options, text)?;
    msaa::choose(menu, &options, index, flag)
}
