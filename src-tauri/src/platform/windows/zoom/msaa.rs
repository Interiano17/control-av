//! Choosing an option of a Zoom menu with MSAA, the accessibility interface older than UI Automation.
//! Zoom refuses Invoke on its menu options ("No se puede realizar la operación") and refuses to give
//! them the focus, but it does the default action of MSAA: `scripts/prueba-invoke-zoom.ps1` showed it
//! on 2026-12-22, for "Destacar para todos" and "Quitar destacado". It does not move the mouse.
//!
//! MSAA reads the menu again on its own. Its list must be the same as the one UI Automation read
//! (`zoom_menu::same_options`), so the option chosen is the one that was checked.

use core::ffi::c_void;

use windows::core::{Interface, BSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::IDispatch;
use windows::Win32::System::Variant::{VariantClear, VARIANT, VT_DISPATCH, VT_I4};
use windows::Win32::UI::Accessibility::{
    AccessibleChildren, AccessibleObjectFromWindow, IAccessible, ROLE_SYSTEM_MENUITEM,
};
use windows::Win32::UI::WindowsAndMessaging::OBJID_CLIENT;

use crate::platform::zoom_menu;
use crate::platform::{PlatformError, Result};

/// MSAA's "the element itself", as opposed to one of its simple children.
const CHILDID_SELF: i32 = 0;
const STATE_SYSTEM_UNAVAILABLE: i32 = 0x1;
/// Zoom's menus are a few panes deep. This only stops a broken tree.
const MAX_DEPTH: usize = 12;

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

/// Adds `child` of `owner` to `found` if it is a menu item.
fn visit(owner: &IAccessible, child: i32, found: &mut Vec<Item>) {
    let id = number(child);
    // SAFETY: plain COM calls on a live object, with a VT_I4 child id.
    let role = unsafe { owner.get_accRole(&id) }.ok().and_then(take_number);
    if role != Some(ROLE_SYSTEM_MENUITEM as i32) {
        return;
    }
    let name = unsafe { owner.get_accName(&id) }.map(|name: BSTR| name.to_string()).unwrap_or_default();
    let state = unsafe { owner.get_accState(&id) }.ok().and_then(take_number).unwrap_or(0);
    found.push(Item { owner: owner.clone(), child, name, enabled: state & STATE_SYSTEM_UNAVAILABLE == 0 });
}

/// Every menu item under `container`, in the order MSAA gives them.
fn walk(container: &IAccessible, depth: usize, found: &mut Vec<Item>) {
    if depth > MAX_DEPTH {
        return;
    }
    // SAFETY: plain COM calls on a live object.
    let count = unsafe { container.accChildCount() }.unwrap_or(0);
    let Ok(count) = usize::try_from(count) else { return };
    if count == 0 {
        return;
    }
    let mut children: Vec<VARIANT> = (0..count).map(|_| VARIANT::default()).collect();
    let mut obtained = 0;
    // SAFETY: the slice has room for `count` children; each one is freed below.
    if unsafe { AccessibleChildren(container, 0, &mut children, &mut obtained) }.is_err() {
        return;
    }
    let obtained = usize::try_from(obtained).unwrap_or(0).min(count);
    for child in children.iter_mut().take(obtained) {
        // SAFETY: `vt` says which field is valid; the IDispatch is cloned (AddRef) before
        // VariantClear releases the one in the VARIANT.
        unsafe {
            let vt = child.Anonymous.Anonymous.vt;
            if vt == VT_DISPATCH {
                let dispatch: Option<IDispatch> = (*child.Anonymous.Anonymous.Anonymous.pdispVal).clone();
                if let Some(inner) = dispatch.and_then(|dispatch| dispatch.cast::<IAccessible>().ok()) {
                    visit(&inner, CHILDID_SELF, found);
                    walk(&inner, depth + 1, found);
                }
            } else if vt == VT_I4 {
                visit(container, child.Anonymous.Anonymous.Anonymous.lVal, found);
            }
            let _ = VariantClear(child);
        }
    }
}

/// The menu items of the window `menu`, as MSAA sees them.
fn items(menu: u64) -> Result<Vec<Item>> {
    let window = HWND(menu as usize as *mut c_void);
    let mut object: *mut c_void = core::ptr::null_mut();
    // SAFETY: asks Windows for the IAccessible of the window; it is owned by `root` below.
    let asked = unsafe { AccessibleObjectFromWindow(window, OBJID_CLIENT.0 as u32, &IAccessible::IID, &mut object) };
    if asked.is_err() || object.is_null() {
        return Err(other("El menú de Zoom no deja que la app elija una opción (MSAA). No se eligió nada."));
    }
    // SAFETY: a valid IAccessible pointer that Windows gave with one reference for us.
    let root = unsafe { IAccessible::from_raw(object) };
    let mut found = Vec::new();
    walk(&root, 0, &mut found);
    Ok(found)
}

/// Chooses option `index` of the menu window `menu`, whose options UI Automation read as `read`.
/// `index` was picked from `read` with `zoom_menu::pick`.
pub fn choose(menu: u64, read: &[(&str, bool)], index: usize) -> Result<()> {
    let found = items(menu)?;
    let seen: Vec<(&str, bool)> = found.iter().map(|item| (item.name.as_str(), item.enabled)).collect();
    zoom_menu::same_options(read, &seen)?;
    let Some(item) = found.get(index) else {
        return Err(other("La app no encontró la opción que había elegido en el menú de Zoom. No se eligió nada."));
    };
    let text = item.name.trim();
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
                assert!(items(id).unwrap().is_empty(), "a button is not a menu item");
                let error = choose(id, &[("Destacar para todos", true)], 0).unwrap_err().to_string();
                assert!(error.contains("no eligió nada"), "{error}");
                let error = choose(id, &[], 0).unwrap_err().to_string();
                assert!(error.contains("No se eligió nada"), "{error}");
                let _ = DestroyWindow(parent);
                CoUninitialize();
            }
        })
        .join()
        .unwrap();
    }
}
