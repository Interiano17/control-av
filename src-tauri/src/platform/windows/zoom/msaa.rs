//! Zoom through MSAA, the accessibility interface older than UI Automation.
//!
//! **The participants panel** is read with it because UI Automation could not with many people: in a
//! meeting of 50 it took 6 seconds or gave no rows, and MSAA always answered in less than one
//! (`scripts/prueba-lista-zoom.ps1`, 2026-12-24). The menu button of a person is pressed with its
//! default action.
//!
//! **An option of a menu** is chosen with it.
//! Zoom refuses Invoke on its menu options ("No se puede realizar la operación") and refuses to give
//! them the focus, but it does the default action of MSAA: `scripts/prueba-invoke-zoom.ps1` showed it
//! on 2026-12-22, for "Destacar para todos" and "Quitar destacado". It does not move the mouse.
//!
//! MSAA reads the menu again on its own. Its list must be the same as the one UI Automation read
//! (`zoom_menu::same_options`), so the option chosen is the one that was checked.

use core::ffi::c_void;
use std::cell::RefCell;
use std::sync::atomic::AtomicBool;

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDispatch;
use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_DISPATCH, VT_I4};
use windows::Win32::UI::Accessibility::{
    AccessibleChildren, AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_BUTTONDROPDOWN, ROLE_SYSTEM_BUTTONMENU,
    ROLE_SYSTEM_LIST, ROLE_SYSTEM_LISTITEM, ROLE_SYSTEM_MENUITEM, ROLE_SYSTEM_OUTLINE, ROLE_SYSTEM_OUTLINEITEM,
    ROLE_SYSTEM_PUSHBUTTON, ROLE_SYSTEM_SPLITBUTTON, ROLE_SYSTEM_STATICTEXT, ROLE_SYSTEM_TEXT,
};
use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;

use crate::platform::desk::Area;
use crate::platform::zoom_menu;
use crate::platform::zoom_panel::{menu_owner, Kind, Node};
use crate::platform::zoom_thread::given_up;
use crate::platform::{PlatformError, Result};

/// MSAA's "the element itself", as opposed to one of its simple children.
const CHILDID_SELF: i32 = 0;
const STATE_SYSTEM_UNAVAILABLE: i32 = 0x1;
/// Zoom's menus are a few panes deep. This only stops a broken tree.
const MAX_DEPTH: usize = 12;
/// The panel had 951 elements with 20 people in sight. These only stop a broken tree.
const MAX_PANEL_DEPTH: usize = 40;
const MAX_ELEMENTS: usize = 20_000;

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

/// One menu item as MSAA sees it: the object that answers for it, and which of its children it is.
struct Item {
    owner: IAccessible,
    child: i32,
    name: String,
    enabled: bool,
}

fn number(value: i32) -> VARIANT {
    let mut variant = VARIANT::default();
    // SAFETY: a VT_I4 VARIANT holds only the number; nothing to free.
    unsafe {
        (*variant.Anonymous.Anonymous).vt = VT_I4;
        (*variant.Anonymous.Anonymous).Anonymous.lVal = value;
    }
    variant
}

/// The number in a VARIANT, if it holds one. The VARIANT is freed.
fn take_number(mut variant: VARIANT) -> Option<i32> {
    // SAFETY: `vt` says which field is valid; VariantClear frees whatever it holds.
    unsafe {
        let value = (variant.Anonymous.Anonymous.vt == VT_I4).then(|| variant.Anonymous.Anonymous.Anonymous.lVal);
        let _ = VariantClear(&mut variant);
        value
    }
}

/// One of the children of an element.
struct Child {
    /// The object that answers for it: itself, or its parent if it is a simple one.
    owner: IAccessible,
    id: i32,
    /// Only what is an object of its own has children.
    has_children: bool,
}

impl Child {
    fn role(&self) -> Option<u32> {
        // SAFETY: a plain COM call on a live object, with a VT_I4 child id. The same goes for the rest.
        let role = unsafe { self.owner.get_accRole(&number(self.id)) }.ok().and_then(take_number)?;
        u32::try_from(role).ok()
    }

    fn name(&self) -> String {
        unsafe { self.owner.get_accName(&number(self.id)) }.map(|name: BSTR| name.to_string()).unwrap_or_default()
    }

    fn enabled(&self) -> bool {
        let state = unsafe { self.owner.get_accState(&number(self.id)) }.ok().and_then(take_number).unwrap_or(0);
        state & STATE_SYSTEM_UNAVAILABLE == 0
    }

    fn area(&self) -> Option<Area> {
        let (mut x, mut y, mut width, mut height) = (0, 0, 0, 0);
        // SAFETY: the four numbers live until the call returns.
        unsafe { self.owner.accLocation(&mut x, &mut y, &mut width, &mut height, &number(self.id)) }.ok()?;
        Some(Area { x, y, width, height })
    }

    fn do_default_action(&self) -> windows::core::Result<()> {
        unsafe { self.owner.accDoDefaultAction(&number(self.id)) }
    }
}

/// The children of an element, in the order MSAA gives them.
fn children(container: &IAccessible) -> Vec<Child> {
    // SAFETY: plain COM calls on a live object.
    let count = unsafe { container.accChildCount() }.unwrap_or(0);
    let Ok(count) = usize::try_from(count) else { return vec![] };
    if count == 0 || count > MAX_ELEMENTS {
        return vec![];
    }
    let mut variants: Vec<VARIANT> = (0..count).map(|_| VARIANT::default()).collect();
    let mut obtained = 0;
    // SAFETY: the slice has room for `count` children; each one is freed below.
    if unsafe { AccessibleChildren(container, 0, &mut variants, &mut obtained) }.is_err() {
        return vec![];
    }
    let obtained = usize::try_from(obtained).unwrap_or(0).min(count);
    let mut found = Vec::with_capacity(obtained);
    for variant in variants.iter_mut().take(obtained) {
        // SAFETY: `vt` says which field is valid; the IDispatch is cloned (AddRef) before
        // VariantClear releases the one in the VARIANT.
        unsafe {
            let vt = variant.Anonymous.Anonymous.vt;
            if vt == VT_DISPATCH {
                let dispatch: Option<IDispatch> = (*variant.Anonymous.Anonymous.Anonymous.pdispVal).clone();
                if let Some(inner) = dispatch.and_then(|dispatch| dispatch.cast::<IAccessible>().ok()) {
                    found.push(Child { owner: inner, id: CHILDID_SELF, has_children: true });
                }
            } else if vt == VT_I4 {
                let id = variant.Anonymous.Anonymous.Anonymous.lVal;
                found.push(Child { owner: container.clone(), id, has_children: false });
            }
            let _ = VariantClear(variant);
        }
    }
    found
}

/// Every menu item under `container`, in the order MSAA gives them.
fn walk(container: &IAccessible, depth: usize, found: &mut Vec<Item>) {
    if depth > MAX_DEPTH {
        return;
    }
    for child in children(container) {
        if child.role() == Some(ROLE_SYSTEM_MENUITEM) {
            found.push(Item {
                name: child.name(),
                enabled: child.enabled(),
                child: child.id,
                owner: child.owner.clone(),
            });
        }
        if child.has_children {
            walk(&child.owner, depth + 1, found);
        }
    }
}

/// What a window offers through MSAA.
fn root(window: u64) -> Option<IAccessible> {
    let window = HWND(window as usize as *mut c_void);
    let mut object: *mut c_void = core::ptr::null_mut();
    // SAFETY: asks Windows for the IAccessible of the window, with one reference for us.
    unsafe {
        let asked = AccessibleObjectFromWindow(window, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut object);
        (asked.is_ok() && !object.is_null()).then(|| IAccessible::from_raw(object))
    }
}

/// The menu items of the window `menu`, as MSAA sees them.
fn items(menu: u64) -> Result<Vec<Item>> {
    let root = root(menu)
        .ok_or_else(|| other("El menú de Zoom no deja que la app elija una opción (MSAA). No se eligió nada."))?;
    let mut found = Vec::new();
    walk(&root, 0, &mut found);
    Ok(found)
}

/// The participants panel, read with MSAA.
pub struct PanelReading {
    pub tree: Node,
    /// In the middle of the participants, where the wheel moves the list.
    pub list_at: Option<(i32, i32)>,
    /// Types of the elements that hold the first menu button, as MSAA numbers them. It tells how to
    /// recognize the rows if this version of Zoom changed them.
    pub path: String,
}

/// The menu button of a participant, with the name it is for.
struct MenuButton {
    name: String,
    button: Child,
}

thread_local! {
    /// The menu buttons of the last reading of a panel, so pressing one does not read it all again.
    static BUTTONS: RefCell<Option<(u64, Vec<MenuButton>)>> = const { RefCell::new(None) };
}

/// Lets go of the last reading. To be called before COM ends on this thread.
pub fn forget() {
    BUTTONS.with_borrow_mut(|kept| *kept = None);
}

struct Reader<'a> {
    prefix: &'a str,
    /// Set when nobody waits for the reading anymore.
    flag: &'a AtomicBool,
    elements: usize,
    buttons: Vec<MenuButton>,
    /// Types of what is being read, from the outside in, and the ones of the first menu button.
    inside: Vec<u32>,
    path: Vec<u32>,
}

impl Reader<'_> {
    fn read(&mut self, container: &IAccessible, depth: usize, in_row: bool) -> Result<Vec<Node>> {
        if depth > MAX_PANEL_DEPTH {
            return Ok(vec![]);
        }
        let mut nodes = Vec::new();
        for child in children(container) {
            // Each element is several calls to Zoom, and a slow one does not need the rest.
            given_up(self.flag)?;
            self.elements += 1;
            if self.elements > MAX_ELEMENTS {
                return Err(other("El panel de participantes de Zoom tiene demasiados elementos."));
            }
            let role = child.role().unwrap_or(0);
            let name = child.name();
            let owner = menu_owner(&name, self.prefix).map(String::from);
            let kind = match role {
                ROLE_SYSTEM_LIST | ROLE_SYSTEM_OUTLINE => Kind::List,
                ROLE_SYSTEM_LISTITEM | ROLE_SYSTEM_OUTLINEITEM => Kind::ListItem,
                ROLE_SYSTEM_STATICTEXT | ROLE_SYSTEM_TEXT => Kind::Text,
                // Its role depends on how Zoom calls a button with a menu. Its text does not.
                _ if owner.is_some() => Kind::SplitButton,
                ROLE_SYSTEM_PUSHBUTTON
                | ROLE_SYSTEM_BUTTONDROPDOWN
                | ROLE_SYSTEM_BUTTONMENU
                | ROLE_SYSTEM_SPLITBUTTON => Kind::Button,
                ROLE_SYSTEM_MENUITEM => Kind::MenuItem,
                _ => Kind::Other,
            };
            self.inside.push(role);
            if owner.is_some() && self.path.is_empty() {
                // The rows come before the button for everybody.
                self.path.clone_from(&self.inside);
            }
            let below = if child.has_children {
                self.read(&child.owner, depth + 1, in_row || kind == Kind::ListItem)?
            } else {
                vec![]
            };
            self.inside.pop();
            // Only the ones of the rows: there is another one for everybody.
            if let Some(name) = owner.filter(|_| in_row && kind == Kind::SplitButton) {
                self.buttons.push(MenuButton { name, button: child });
            }
            // Whether it is enabled only matters for the button that is pressed, and it is asked then.
            nodes.push(Node { kind, name, enabled: true, children: below });
        }
        Ok(nodes)
    }
}

fn read(panel: u64, prefix: &str, flag: &AtomicBool) -> Result<(Node, Vec<MenuButton>, String)> {
    let root = root(panel).ok_or_else(|| {
        other("El panel de participantes de Zoom no se deja leer (MSAA). Prueba la otra forma de leerlo, en Configuración.")
    })?;
    let mut reader = Reader { prefix: prefix.trim(), flag, elements: 0, buttons: vec![], inside: vec![], path: vec![] };
    let children = reader.read(&root, 0, false)?;
    let path = reader.path.iter().map(u32::to_string).collect::<Vec<_>>().join(">");
    Ok((Node { kind: Kind::Other, name: String::new(), enabled: true, children }, reader.buttons, path))
}

/// Between the first and the last participant, and to the left of their buttons.
fn list_at(buttons: &[MenuButton]) -> Option<(i32, i32)> {
    let (first, last) = (buttons.first()?.button.area()?, buttons.last()?.button.area()?);
    Some((first.x - 100, (first.y + last.y + last.height) / 2))
}

pub fn read_panel(panel: u64, prefix: &str, flag: &AtomicBool) -> Result<PanelReading> {
    forget();
    let (tree, buttons, path) = read(panel, prefix, flag)?;
    let list_at = list_at(&buttons);
    BUTTONS.with_borrow_mut(|kept| *kept = Some((panel, buttons)));
    Ok(PanelReading { tree, list_at, path })
}

/// The only button in the list for that name, if it still says so.
fn only_one(buttons: Vec<MenuButton>, prefix: &str, name: &str) -> std::result::Result<Child, usize> {
    let mut found: Vec<Child> = buttons.into_iter().filter(|kept| kept.name == name).map(|kept| kept.button).collect();
    // Zoom may use the same element for another row after moving the list.
    found.retain(|button| menu_owner(&button.name(), prefix) == Some(name));
    match found.len() {
        1 => Ok(found.remove(0)),
        count => Err(count),
    }
}

/// Opens the menu of `name` with the default action of its button in the panel.
pub fn press_menu_button(panel: u64, prefix: &str, name: &str, flag: &AtomicBool) -> Result<()> {
    let prefix = prefix.trim();
    let kept = BUTTONS.with_borrow_mut(Option::take).filter(|(window, _)| *window == panel);
    let button = match kept.and_then(|(_, buttons)| only_one(buttons, prefix, name).ok()) {
        Some(button) => button,
        None => only_one(read(panel, prefix, flag)?.1, prefix, name).map_err(|count| {
            other(format!(
                "Se encontraron {count} botones «{prefix} {name}» en el panel de participantes de Zoom, y debe haber uno."
            ))
        })?,
    };
    if !button.enabled() {
        return Err(other(format!("El botón «{prefix} {name}» de Zoom está deshabilitado.")));
    }
    given_up(flag)?;
    button.do_default_action().map_err(|error| {
        other(format!(
            "Zoom no dejó presionar «{prefix} {name}» (MSAA): {error}. Prueba la otra forma de abrir el menú, en Configuración."
        ))
    })
}

/// Chooses option `index` of the menu window `menu`, whose options UI Automation read as `read`.
/// `index` was picked from `read` with `zoom_menu::pick`.
pub fn choose(menu: u64, read: &[(&str, bool)], index: usize, flag: &AtomicBool) -> Result<()> {
    let found = items(menu)?;
    let seen: Vec<(&str, bool)> = found.iter().map(|item| (item.name.as_str(), item.enabled)).collect();
    zoom_menu::same_options(read, &seen)?;
    let Some(item) = found.get(index) else {
        return Err(other("La app no encontró la opción que había elegido en el menú de Zoom. No se eligió nada."));
    };
    let text = item.name.trim();
    given_up(flag)?;
    // SAFETY: a plain COM call on a live object, with a VT_I4 child id.
    unsafe { item.owner.accDoDefaultAction(&number(item.child)) }
        .map_err(|error| other(format!("Zoom no dejó elegir «{text}» en su menú (MSAA): {error}")))
}

#[cfg(test)]
mod tests {
    use windows::core::w;
    use windows::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, WINDOW_EX_STYLE, WS_CHILD, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    use super::*;

    /// A hidden window of this computer with a button: MSAA lists its parts (the button comes as an
    /// object of its own), none is a menu item, and nothing is chosen in it.
    #[test]
    fn nothing_is_chosen_in_a_window_that_is_not_a_menu() {
        std::thread::spawn(|| {
            // SAFETY: COM and two windows of this thread, destroyed at the end.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                let none = WINDOW_EX_STYLE(0);
                let parent = CreateWindowExW(
                    none,
                    w!("STATIC"),
                    w!("Control AV MSAA"),
                    WS_OVERLAPPEDWINDOW,
                    0,
                    0,
                    300,
                    200,
                    None,
                    None,
                    None,
                    None,
                )
                .unwrap();
                CreateWindowExW(
                    none,
                    w!("BUTTON"),
                    w!("Destacar para todos"),
                    WS_CHILD | WS_VISIBLE,
                    10,
                    10,
                    150,
                    30,
                    Some(parent),
                    None,
                    None,
                    None,
                )
                .unwrap();
                let id = parent.0 as usize as u64;
                let waited = AtomicBool::new(false);
                assert!(items(id).unwrap().is_empty(), "a button is not a menu item");
                let error = choose(id, &[("Destacar para todos", true)], 0, &waited).unwrap_err().to_string();
                assert!(error.contains("no eligió nada"), "{error}");
                let error = choose(id, &[], 0, &waited).unwrap_err().to_string();
                assert!(error.contains("No se eligió nada"), "{error}");

                // The same window read as if it were the panel, with a button that would be the menu
                // of a person called "todos". It is not in a row, so it is nobody's. Wine gives no
                // name for the button, so what it is taken for is not checked here.
                let reading = read_panel(id, "Destacar para", &waited).unwrap();
                assert!(!reading.tree.children.is_empty());
                assert_eq!(reading.list_at, None);
                let error = press_menu_button(id, "Destacar para", "todos", &waited).unwrap_err().to_string();
                assert!(error.contains("0 botones"), "{error}");
                assert!(read_panel(id, "Destacar para", &AtomicBool::new(true)).is_err(), "nobody waits for it");
                forget();
                let _ = DestroyWindow(parent);
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }
}
