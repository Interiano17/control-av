//! Which screens there are, where they are and which monitor each one is.

use std::mem::size_of;

use ::windows::core::BOOL;
use ::windows::Win32::Devices::Display::{
    DisplayConfigGetDeviceInfo, GetDisplayConfigBufferSizes, QueryDisplayConfig,
    DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME, DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
    DISPLAYCONFIG_DEVICE_INFO_HEADER, DISPLAYCONFIG_PATH_INFO, DISPLAYCONFIG_SOURCE_DEVICE_NAME,
    DISPLAYCONFIG_TARGET_DEVICE_NAME, QDC_ONLY_ACTIVE_PATHS,
};
use ::windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, LPARAM, RECT};
use ::windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW};
use ::windows::Win32::UI::WindowsAndMessaging::MONITORINFOF_PRIMARY;
use async_trait::async_trait;

use super::{on_windows, text};
use crate::platform::{Display, Displays, PlatformError, Result};

pub struct WindowsDisplays;

#[async_trait]
impl Displays for WindowsDisplays {
    async fn list(&self) -> Result<Vec<Display>> {
        on_windows(|_| read()).await
    }
}

/// A monitor connected to one of the screens.
struct Monitor {
    /// The screen that shows on it, like `\\.\DISPLAY4`.
    device: String,
    id: String,
    name: String,
}

pub fn read() -> Result<Vec<Display>> {
    let monitors = monitors();
    let mut displays: Vec<Display> = screens()?
        .into_iter()
        .map(|(device, area, primary)| {
            // Two monitors that show the same are one screen. Any of them works, if it is always the same.
            let monitor =
                monitors.iter().filter(|monitor| monitor.device == device).min_by(|one, other| one.id.cmp(&other.id));
            Display {
                index: number(&device),
                id: monitor.map(|monitor| monitor.id.clone()).unwrap_or_default(),
                name: monitor.map(|monitor| monitor.name.clone()).unwrap_or_default(),
                x: area.left,
                y: area.top,
                width: area.right - area.left,
                height: area.bottom - area.top,
                primary,
            }
        })
        .collect();
    displays.sort_by_key(|display| display.index);
    Ok(displays)
}

fn number(device: &str) -> u32 {
    device.trim_start_matches(|character: char| !character.is_ascii_digit()).parse().unwrap_or(0)
}

fn screens() -> Result<Vec<(String, RECT, bool)>> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the call to `EnumDisplayMonitors`.
        unsafe { &mut *(list.0 as *mut Vec<HMONITOR>) }.push(monitor);
        true.into()
    }
    let mut found: Vec<HMONITOR> = Vec::new();
    // SAFETY: the callback only receives the vector, and only during this call.
    let listed = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut found as isize)) };
    if !listed.as_bool() || found.is_empty() {
        return Err(PlatformError::Other("Windows no dijo qué pantallas hay.".into()));
    }
    // One that was unplugged just now has no information and is left out.
    Ok(found.into_iter().filter_map(screen).collect())
}

fn screen(monitor: HMONITOR) -> Option<(String, RECT, bool)> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
    // SAFETY: `cbSize` says that the extended structure is the one passed.
    unsafe { GetMonitorInfoW(monitor, (&raw mut info).cast()) }.as_bool().then(|| {
        let primary = info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0;
        (text(&info.szDevice), info.monitorInfo.rcMonitor, primary)
    })
}

/// Empty if Windows cannot say. The screens are still listed, but they cannot be chosen.
fn monitors() -> Vec<Monitor> {
    active_paths().iter().filter_map(monitor).collect()
}

fn active_paths() -> Vec<DISPLAYCONFIG_PATH_INFO> {
    // A screen may be connected between asking for the size and reading, so it is tried again.
    for _ in 0..3 {
        let (mut path_count, mut mode_count) = (0, 0);
        // SAFETY: both counters are valid for writing.
        let sized = unsafe { GetDisplayConfigBufferSizes(QDC_ONLY_ACTIVE_PATHS, &mut path_count, &mut mode_count) };
        if sized.is_err() {
            return vec![];
        }
        let mut paths = vec![Default::default(); path_count as usize];
        let mut modes = vec![Default::default(); mode_count as usize];
        // SAFETY: both vectors have the size that the counters say.
        let read = unsafe {
            QueryDisplayConfig(
                QDC_ONLY_ACTIVE_PATHS,
                &mut path_count,
                paths.as_mut_ptr(),
                &mut mode_count,
                modes.as_mut_ptr(),
                None,
            )
        };
        if read.is_ok() {
            paths.truncate(path_count as usize);
            return paths;
        }
        if read != ERROR_INSUFFICIENT_BUFFER {
            return vec![];
        }
    }
    vec![]
}

fn monitor(path: &DISPLAYCONFIG_PATH_INFO) -> Option<Monitor> {
    let mut source = DISPLAYCONFIG_SOURCE_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_SOURCE_NAME,
            size: size_of::<DISPLAYCONFIG_SOURCE_DEVICE_NAME>() as u32,
            adapterId: path.sourceInfo.adapterId,
            id: path.sourceInfo.id,
        },
        ..Default::default()
    };
    let mut target = DISPLAYCONFIG_TARGET_DEVICE_NAME {
        header: DISPLAYCONFIG_DEVICE_INFO_HEADER {
            r#type: DISPLAYCONFIG_DEVICE_INFO_GET_TARGET_NAME,
            size: size_of::<DISPLAYCONFIG_TARGET_DEVICE_NAME>() as u32,
            adapterId: path.targetInfo.adapterId,
            id: path.targetInfo.id,
        },
        ..Default::default()
    };
    // SAFETY: each header says the type and size of the structure it belongs to.
    let read = unsafe {
        DisplayConfigGetDeviceInfo(&mut source.header) == 0 && DisplayConfigGetDeviceInfo(&mut target.header) == 0
    };
    read.then(|| Monitor {
        device: text(&source.viewGdiDeviceName),
        id: text(&target.monitorDevicePath),
        name: text(&target.monitorFriendlyDeviceName),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_number_comes_from_the_device_name() {
        assert_eq!(number(r"\\.\DISPLAY4"), 4);
        assert_eq!(number(r"\\.\DISPLAY12"), 12);
        assert_eq!(number("WinDisc"), 0);
    }

    /// Against the screens of the computer that runs it.
    #[tokio::test]
    async fn lists_the_screens_of_this_computer() {
        let displays = WindowsDisplays.list().await.unwrap();
        println!("{displays:#?}");
        assert_eq!(displays.iter().filter(|display| display.primary).count(), 1);
        for display in &displays {
            assert!(display.width > 0 && display.height > 0);
            if display.primary {
                assert_eq!((display.x, display.y), (0, 0));
            }
        }
        // Reading again must give the same, or the chosen screen would be lost.
        assert_eq!(WindowsDisplays.list().await.unwrap(), displays);
    }
}
