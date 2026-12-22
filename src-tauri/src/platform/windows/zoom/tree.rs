//! Turns the participants panel or a menu of Zoom, as UI Automation sees it, into a `Node` tree.
//! Everything is asked for in one call and then read from the copy that Windows returns, so a big
//! list stays quick.

use uiautomation::core::UIElement;
use uiautomation::types::{ControlType, ElementMode, Handle, TreeScope, UIProperty};
use uiautomation::UIAutomation;

use crate::platform::zoom_panel::{Kind, Node};
use crate::platform::{PlatformError, Result};

/// Far more than a full meeting needs. A tree without end would mean something else is being read.
const MAX_NODES: usize = 20_000;
const MAX_DEPTH: usize = 40;

fn failed(error: uiautomation::Error) -> PlatformError {
    PlatformError::Other(format!("No se pudo leer el panel de participantes de Zoom: {error}"))
}

/// The panel or menu whose window is `window`, with the same view that `scripts/diagnostico.ps1`
/// reads.
pub fn read(automation: &UIAutomation, window: u64) -> Result<Node> {
    let request = automation.create_cache_request().map_err(failed)?;
    for property in [UIProperty::Name, UIProperty::ControlType, UIProperty::IsEnabled] {
        request.add_property(property).map_err(failed)?;
    }
    request.set_tree_scope(TreeScope::Subtree).map_err(failed)?;
    request.set_tree_filter(automation.get_control_view_condition().map_err(failed)?).map_err(failed)?;
    // Only the copy: nothing in it can act on Zoom.
    request.set_element_mode(ElementMode::None).map_err(failed)?;
    let handle = isize::try_from(window).map_err(|_| PlatformError::WindowNotFound("panel de participantes".into()))?;
    let root = automation.element_from_handle_build_cache(Handle::from(handle), &request).map_err(failed)?;
    let mut count = 0;
    convert(&root, 0, &mut count)
}

fn convert(element: &UIElement, depth: usize, count: &mut usize) -> Result<Node> {
    *count += 1;
    if *count > MAX_NODES {
        return Err(PlatformError::Other("El panel de participantes de Zoom tiene demasiados elementos.".into()));
    }
    let kind = match element.get_cached_control_type().map_err(failed)? {
        ControlType::List => Kind::List,
        ControlType::ListItem => Kind::ListItem,
        ControlType::Text => Kind::Text,
        ControlType::Button => Kind::Button,
        ControlType::SplitButton => Kind::SplitButton,
        ControlType::MenuItem => Kind::MenuItem,
        _ => Kind::Other,
    };
    // Windows gives no list at all for an element without children.
    let below = if depth < MAX_DEPTH { element.get_cached_children().unwrap_or_default() } else { Vec::new() };
    let children = below.iter().map(|child| convert(child, depth + 1, count)).collect::<Result<Vec<_>>>()?;
    Ok(Node {
        kind,
        name: element.get_cached_name().map_err(failed)?,
        enabled: element.is_cached_enabled().map_err(failed)?,
        children,
    })
}
