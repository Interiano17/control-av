//! What is open on the screens, and the rules to change it. Real and simulated windows share all of
//! this, so it can be tested without Windows.

use std::sync::{Arc, Mutex, MutexGuard};

use super::timer_guard::{same_program, TimerGuard};
use super::{Display, PlatformError, Result, WindowInfo, WindowRef};
use crate::config::WindowPattern;

/// Windows may leave a window a pixel away from where it was asked to.
const TOLERANCE: i32 = 2;
/// How far the border of a maximized window may stick out of its screen. It is 8 pixels at 100 %.
const MAX_OVERHANG: i32 = 32;
/// Smaller windows, like notifications, do not change what is seen on a screen: 1 / 10 of it.
const NOTICEABLE: i64 = 10;
/// The taskbar and the desktop. They are always there.
const SHELL: [&str; 4] = ["Shell_TrayWnd", "Shell_SecondaryTrayWnd", "Progman", "WorkerW"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Area {
    pub fn from_edges(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self { x: left, y: top, width: right - left, height: bottom - top }
    }

    /// The part inside another area.
    fn cut(self, other: Area) -> Option<Area> {
        let (left, top) = (self.x.max(other.x), self.y.max(other.y));
        let right = (self.x + self.width).min(other.x + other.width);
        let bottom = (self.y + self.height).min(other.y + other.height);
        (left < right && top < bottom).then(|| Self::from_edges(left, top, right, bottom))
    }

    pub fn touches(self, other: Area) -> bool {
        self.cut(other).is_some()
    }

    fn pixels(self) -> i64 {
        i64::from(self.width) * i64::from(self.height)
    }

    fn shared_with(self, other: Area) -> i64 {
        self.cut(other).map_or(0, Self::pixels)
    }

    pub fn grown(self, by: i32) -> Area {
        Area { x: self.x - by, y: self.y - by, width: self.width + 2 * by, height: self.height + 2 * by }
    }

    pub fn close_to(self, other: Area) -> bool {
        [
            self.x - other.x,
            self.y - other.y,
            self.x + self.width - other.x - other.width,
            self.y + self.height - other.y - other.height,
        ]
        .iter()
        .all(|distance| distance.abs() <= TOLERANCE)
    }

    /// Well inside this screen, far from its neighbours.
    fn centered(self) -> Area {
        Area {
            x: self.x + self.width / 8,
            y: self.y + self.height / 8,
            width: self.width * 3 / 4,
            height: self.height * 3 / 4,
        }
    }
}

impl Display {
    pub fn area(&self) -> Area {
        Area { x: self.x, y: self.y, width: self.width, height: self.height }
    }
}

/// A window that can be seen, or minimized. Hidden ones are left out when reading.
#[derive(Clone, Debug, PartialEq)]
pub struct OpenWindow {
    pub id: u64,
    pub title: String,
    /// Empty if Windows does not say.
    pub program: String,
    pub class_name: String,
    /// The window this one always stays above, or 0.
    pub owner: u64,
    /// First owner in the chain. The same for all the windows that move together.
    pub root: u64,
    /// As Windows places it, with borders that are not seen.
    pub frame: Area,
    /// What is seen when it is not maximized.
    pub bounds: Area,
    /// Where it goes when it stops being maximized.
    pub normal: Area,
    pub maximized: bool,
    pub minimized: bool,
    /// "Siempre encima".
    pub topmost: bool,
    /// Lets clicks through, like the ones that draw over the whole screen without being noticed.
    pub overlay: bool,
    /// It belongs to this app.
    pub own: bool,
    /// The window of a Store app inside this one, which is only its frame. OBS lists the title of the
    /// one inside, but looks for the title of the frame.
    pub inner: Option<WindowRef>,
}

/// The window of JW Library for the TVs, with the one inside it.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaWindow {
    pub window: WindowRef,
    pub inner: Option<WindowRef>,
}

impl MediaWindow {
    /// OBS needs it in both.
    pub fn has_title(&self, title: &str) -> bool {
        self.window.title == title && self.inner.as_ref().is_none_or(|inner| inner.title == title)
    }

    /// The title of whichever does not have this one.
    pub fn title_without(&self, title: &str) -> String {
        let both = std::iter::once(&self.window).chain(&self.inner);
        both.map(|window| &window.title).find(|now| *now != title).cloned().unwrap_or_default()
    }
}

/// Where a window is, to put it back there.
#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    /// Number of its screen.
    pub display: u32,
    pub frame: Area,
    pub area: Area,
    pub normal: Area,
    pub maximized: bool,
    pub topmost: bool,
}

impl Placement {
    /// Exactly the whole screen, without borders, like a full screen projector. A maximized window
    /// does not count: its border sticks out of the screen.
    pub fn fills(&self, screen: Area) -> bool {
        self.frame.close_to(screen) && self.area.close_to(screen)
    }

    pub fn matches(&self, other: &Placement) -> bool {
        self.frame.close_to(other.frame) && self.maximized == other.maximized && self.topmost == other.topmost
    }
}

impl WindowPattern {
    /// The program must be the same one. For the title and the class, a part is enough.
    fn matches(&self, window: &OpenWindow, desk: &Desk) -> bool {
        let has = |text: &str, part: &str| text.to_lowercase().contains(&part.trim().to_lowercase());
        !self.is_empty()
            && has(&window.title, &self.title)
            && has(&window.class_name, &self.class_name)
            && (self.process.trim().is_empty() || same_program(&window.program, &self.process))
            && self.owns.as_ref().is_none_or(|owns| desk.owns(window.id, &owns.class_name) == owns.expected)
    }

    fn of(window: &OpenWindow) -> Self {
        // These classes are different each time the program opens.
        let changes = window.class_name.contains(['[', ':', ';']) || window.class_name.starts_with("WindowsForms10");
        Self {
            title: window.title.clone(),
            process: window.program.clone(),
            class_name: if changes { String::new() } else { window.class_name.clone() },
            owns: None,
        }
    }
}

/// Everything on the screens at one moment.
#[derive(Clone, Debug, Default)]
pub struct Desk {
    pub displays: Vec<Display>,
    /// Front to back.
    pub windows: Vec<OpenWindow>,
    /// Owner and class of every window that has an owner, even the hidden ones.
    pub owned: Vec<(u64, String)>,
}

impl Desk {
    pub fn window(&self, window: &WindowRef) -> Result<&OpenWindow> {
        self.windows
            .iter()
            .find(|open| open.id == window.id)
            .ok_or_else(|| PlatformError::WindowNotFound(window.title.clone()))
    }

    fn owns(&self, window: u64, class_name: &str) -> bool {
        self.owned.iter().any(|(owner, owned)| *owner == window && owned.eq_ignore_ascii_case(class_name))
    }

    /// Screen where most of an area is.
    pub fn home(&self, area: Area) -> Option<&Display> {
        self.displays
            .iter()
            .filter(|display| area.touches(display.area()))
            .max_by_key(|display| area.shared_with(display.area()))
    }

    /// What is seen of a window. The border that a maximized one leaves on the next screen is not.
    pub fn area(&self, window: &OpenWindow) -> Area {
        if !window.maximized {
            return window.bounds;
        }
        self.home(window.frame)
            .filter(|home| window.frame.cut(home.area().grown(MAX_OVERHANG)) == Some(window.frame))
            .and_then(|home| window.frame.cut(home.area()))
            .unwrap_or(window.frame)
    }

    /// Never picks one of several.
    pub fn find(&self, pattern: &WindowPattern) -> Result<Option<WindowRef>> {
        let found: Vec<_> = self.windows.iter().filter(|window| !window.own && pattern.matches(window, self)).collect();
        match found.as_slice() {
            [] => Ok(None),
            [window] => Ok(Some(WindowRef::from(*window))),
            several => {
                let titles: Vec<_> = several.iter().map(|window| format!("«{}»", window.title)).collect();
                Err(PlatformError::SeveralWindows { count: several.len(), titles: titles.join(", ") })
            }
        }
    }

    /// Whether a window is of JW Library, whichever of them was chosen in Settings. The title says
    /// nothing, because the app changes one of them. It only counts for a minimized window: Windows
    /// does not say its program then, and all the Store apps have the same class.
    fn is_jw(window: &OpenWindow, pattern: &WindowPattern) -> bool {
        let clean = |text: &str| text.trim().to_lowercase();
        if window.own || !clean(&window.class_name).contains(&clean(&pattern.class_name)) {
            return false;
        }
        if !window.program.is_empty() {
            return same_program(&window.program, &pattern.process);
        }
        let (title, chosen) = (clean(&window.title), clean(&pattern.title));
        let alike = title.contains(&chosen) || chosen.contains(&title);
        window.minimized && !title.is_empty() && !chosen.is_empty() && alike
    }

    /// The window of JW Library for the TVs: the only one on that screen, with another one elsewhere,
    /// even minimized. `None` if there is none on the TVs. `title` is the one that the app gives it.
    pub fn find_media(&self, pattern: &WindowPattern, title: &str, tv: &Display) -> Result<Option<MediaWindow>> {
        let other = |message: String| Err(PlatformError::Other(message));
        // Where that monitor is now, in case the screens changed.
        let Some(tv) = self.displays.iter().find(|screen| !screen.id.is_empty() && screen.id == tv.id) else {
            return other("La pantalla de las teles ya no está conectada.".into());
        };
        let on_tv = |window: &OpenWindow| {
            !window.minimized && self.home(self.area(window)).is_some_and(|home| home.id == tv.id)
        };
        let (here, elsewhere): (Vec<_>, Vec<_>) =
            self.windows.iter().filter(|window| Self::is_jw(window, pattern)).partition(|window| on_tv(window));
        match here.as_slice() {
            [] => Ok(None),
            [_] if elsewhere.is_empty() => other(
                "Solo hay una ventana de JW Library, en las teles, y la app no sabe si es la multimedia o la principal. \
                 Abre las dos: la multimedia en las teles y la principal en otra pantalla."
                    .into(),
            ),
            [_] if !title.is_empty() && elsewhere.iter().any(|window| window.title == title) => other(format!(
                "Otra ventana de JW Library, fuera de las teles, ya se llama «{title}», y la app no cambia ninguna. \
                 Deja la multimedia en las teles y la principal en otra pantalla. Si sigue igual, cierra JW Library y \
                 ábrela otra vez."
            )),
            [media] => Ok(Some(MediaWindow { window: WindowRef::from(*media), inner: media.inner.clone() })),
            several => other(format!(
                "Hay {} ventanas de JW Library en las teles, y la app no sabe cuál es la multimedia. Deja ahí solo la \
                 multimedia y mueve la principal a otra pantalla.",
                several.len()
            )),
        }
    }

    /// Visible windows of this class whose owner is `owner`, like a menu of Zoom.
    // Only the real Zoom uses menus. Elsewhere it is still built, to be tested.
    #[cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]
    pub fn owned_by(&self, owner: u64, class_name: &str) -> Vec<WindowRef> {
        let class_name = class_name.trim();
        if class_name.is_empty() {
            return vec![];
        }
        let found = self.windows.iter().filter(|window| {
            window.owner == owner && !window.minimized && window.class_name.eq_ignore_ascii_case(class_name)
        });
        found.map(WindowRef::from).collect()
    }

    pub fn find_all(&self, pattern: &WindowPattern) -> Vec<WindowRef> {
        let found = self.windows.iter().filter(|window| !window.own && pattern.matches(window, self));
        found.map(WindowRef::from).collect()
    }

    /// A projector of OBS on that screen: its program and title, and the whole screen without borders.
    /// The main window of OBS has borders, even maximized.
    fn is_projector(&self, window: &OpenWindow, pattern: &WindowPattern, screen: Area) -> bool {
        let named = !pattern.title.trim().is_empty() && !pattern.process.trim().is_empty();
        let fills = window.frame.close_to(screen) && self.area(window).close_to(screen);
        named && !window.minimized && pattern.matches(window, self) && fills
    }

    fn covers(&self, window: &OpenWindow, screen: Area) -> bool {
        !window.own
            && !window.minimized
            && !window.overlay
            && !SHELL.contains(&window.class_name.as_str())
            && self.area(window).shared_with(screen) * NOTICEABLE >= screen.pixels()
    }

    /// The window that is seen on a screen.
    pub fn shown_on(&self, screen: Area) -> Option<&OpenWindow> {
        let mut shown = self.windows.iter().find(|window| self.covers(window, screen))?;
        // A menu or a toolbar of a window counts as that window.
        while let Some(owner) =
            self.windows.iter().find(|window| window.id == shown.owner && self.covers(window, screen))
        {
            shown = owner;
        }
        Some(shown)
    }

    /// Whether another window that is always on top would hide this one.
    fn has_rivals(&self, window: &OpenWindow) -> bool {
        let Some(home) = self.home(self.area(window)) else { return false };
        self.windows.iter().any(|rival| rival.topmost && rival.root != window.root && self.covers(rival, home.area()))
    }

    pub fn placement(&self, window: &WindowRef, kept: &Kept) -> Result<Placement> {
        let window = self.window(window)?;
        if window.minimized {
            return Err(PlatformError::WindowMinimized(window.title.clone()));
        }
        let area = self.area(window);
        let home = self.home(area).ok_or_else(|| {
            PlatformError::Other(format!("La ventana «{}» está fuera de las pantallas.", window.title))
        })?;
        Ok(Placement {
            display: home.index,
            frame: window.frame,
            area,
            normal: window.normal,
            maximized: window.maximized,
            topmost: window.topmost && !kept.contains(window.id),
        })
    }

    /// Windows that make sense to choose in Settings.
    pub fn choices(&self) -> Vec<WindowInfo> {
        self.windows
            .iter()
            .filter(|window| !window.own && !window.overlay && !SHELL.contains(&window.class_name.as_str()))
            .filter(|window| !window.title.trim().is_empty() && window.frame.pixels() > 0)
            .map(|window| WindowInfo {
                pattern: WindowPattern::of(window),
                display: self.home(self.area(window)).filter(|_| !window.minimized).map(|display| display.index),
                minimized: window.minimized,
                always_on_top: window.topmost,
            })
            .collect()
    }
}

impl From<&OpenWindow> for WindowRef {
    fn from(window: &OpenWindow) -> Self {
        Self { id: window.id, title: window.title.clone() }
    }
}

/// Windows that the app left "siempre encima" because another one was. They go back to normal when
/// something else is shown. Locked only for an instant, so a stuck action never stops the next one.
#[derive(Clone, Default)]
pub struct Kept(Arc<Mutex<Vec<(WindowRef, String)>>>);

impl Kept {
    fn list(&self) -> MutexGuard<'_, Vec<(WindowRef, String)>> {
        self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn contains(&self, id: u64) -> bool {
        self.list().iter().any(|(window, _)| window.id == id)
    }

    fn add(&self, window: &OpenWindow) {
        self.remove(window.id);
        self.list().push((window.into(), window.program.clone()));
    }

    fn remove(&self, id: u64) {
        self.list().retain(|(window, _)| window.id != id);
    }
}

/// The few things that can be done to a window. Everything else is built from them.
pub trait Hands {
    /// Reads everything again.
    fn look(&self) -> Result<Desk>;
    /// Fails if the window does not answer. Changing it would block until it does.
    fn wait_until_ready(&self, window: &WindowRef) -> Result<()>;
    /// Fails if nobody waits for this action anymore, because it already counts as failed.
    fn still_wanted(&self) -> Result<()>;

    /// Above all the others, or above all the ones that are not always on top.
    fn set_topmost(&mut self, id: u64, on: bool) -> Result<()>;
    /// Not maximized, at this place.
    fn place(&mut self, id: u64, area: Area) -> Result<()>;
    /// On the screen where it is.
    fn maximize(&mut self, id: u64) -> Result<()>;
    /// Exactly here, borders included.
    fn set_frame(&mut self, id: u64, frame: Area) -> Result<()>;
    fn set_title(&mut self, id: u64, title: &str) -> Result<()>;
    /// Asks the window to close, as its program would if somebody pressed Esc on a projector.
    fn close(&mut self, id: u64) -> Result<()>;
}

/// The only way to change a window. The guard goes last, right before the change.
fn change<H: Hands>(
    hands: &mut H,
    guard: &TimerGuard,
    window: &WindowRef,
    destination: Option<Area>,
    act: impl FnOnce(&mut H) -> Result<()>,
) -> Result<()> {
    hands.wait_until_ready(window)?;
    guard.check(&hands.look()?, window, destination)?;
    hands.still_wanted()?;
    act(hands)
}

/// Puts a window above the others without moving it or giving it the focus.
pub fn raise<H: Hands>(hands: &mut H, guard: &TimerGuard, kept: &Kept, window: &WindowRef) -> Result<()> {
    let id = window.id;
    {
        let desk = hands.look()?;
        let open = desk.window(window)?;
        if open.minimized {
            return Err(PlatformError::WindowMinimized(open.title.clone()));
        }
        if !open.topmost {
            kept.add(open);
        }
    }
    // First the new one goes up and then the old one goes down, so nothing else is seen in between.
    change(hands, guard, window, None, |hands| hands.set_topmost(id, true))?;
    release_others(hands, guard, kept, window)?;
    if kept.contains(id) {
        let desk = hands.look()?;
        if !desk.has_rivals(desk.window(window)?) {
            change(hands, guard, window, None, |hands| hands.set_topmost(id, false))?;
            kept.remove(id);
        }
    }
    Ok(())
}

fn release_others<H: Hands>(hands: &mut H, guard: &TimerGuard, kept: &Kept, shown: &WindowRef) -> Result<()> {
    let others: Vec<_> = kept.list().iter().filter(|(window, _)| window.id != shown.id).cloned().collect();
    for (window, program) in others {
        let desk = hands.look()?;
        let Ok(open) = desk.window(&window) else { continue };
        // Windows reuses the numbers of closed windows.
        let same = open.topmost && open.program == program;
        // One that does not answer can wait until next time: what has to be seen is already above it.
        if !same || change(hands, guard, &window, None, |hands| hands.set_topmost(window.id, false)).is_ok() {
            kept.remove(window.id);
        }
    }
    Ok(())
}

/// Changes the title and nothing else. A Store app needs it in its frame and in the window inside.
pub fn rename<H: Hands>(hands: &mut H, guard: &TimerGuard, window: &WindowRef, title: &str) -> Result<()> {
    change(hands, guard, window, None, |hands| hands.set_title(window.id, title))?;
    let inner = hands.look()?.window(window)?.inner.clone();
    let Some(inner) = inner else { return Ok(()) };
    // The frame and the window inside belong to different programs, and either may be frozen.
    hands.wait_until_ready(&inner)?;
    change(hands, guard, window, None, |hands| hands.set_title(inner.id, title))
}

/// Closes the projector of OBS on a screen. With any doubt it closes nothing.
pub fn close_projector<H: Hands>(
    hands: &mut H,
    guard: &TimerGuard,
    window: &WindowRef,
    pattern: &WindowPattern,
    display: &Display,
) -> Result<()> {
    {
        let desk = hands.look()?;
        // Already closed, by hand or by OBS.
        let Ok(open) = desk.window(window) else { return Ok(()) };
        // Where that monitor is now, in case the screens changed.
        let screen = desk.displays.iter().find(|screen| !screen.id.is_empty() && screen.id == display.id);
        if !screen.is_some_and(|screen| desk.is_projector(open, pattern, screen.area())) {
            return Err(PlatformError::Other(format!(
                "La ventana «{}» ya no parece el proyector de OBS de las teles, y la app no la cierra.",
                open.title
            )));
        }
    }
    change(hands, guard, window, None, |hands| hands.close(window.id))
}

/// Closes a menu of Zoom without choosing anything. With any doubt it closes nothing.
// Only the real Zoom uses menus. Elsewhere it is still built, to be tested.
#[cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]
pub fn close_menu<H: Hands>(
    hands: &mut H,
    guard: &TimerGuard,
    menu: &WindowRef,
    owner: &WindowRef,
    class_name: &str,
) -> Result<()> {
    {
        let desk = hands.look()?;
        // Already closed, by Zoom or by hand.
        let Ok(open) = desk.window(menu) else { return Ok(()) };
        if !desk.owned_by(owner.id, class_name).iter().any(|found| found.id == open.id) {
            return Err(PlatformError::Other(
                "La ventana que la app iba a cerrar ya no parece el menú de Zoom, y no la cierra. Cierra el menú con Esc."
                    .into(),
            ));
        }
    }
    change(hands, guard, menu, None, |hands| hands.close(menu.id))
}

/// Moves a window to a screen, maximized and on top.
pub fn move_to<H: Hands>(
    hands: &mut H,
    guard: &TimerGuard,
    kept: &Kept,
    window: &WindowRef,
    display: &Display,
) -> Result<()> {
    let target = {
        let desk = hands.look()?;
        let open = desk.window(window)?;
        if open.minimized {
            return Err(PlatformError::WindowMinimized(open.title.clone()));
        }
        // Where that monitor is now, in case the screens changed.
        let screen = desk.displays.iter().find(|screen| !screen.id.is_empty() && screen.id == display.id);
        screen.ok_or_else(|| PlatformError::Other("La pantalla de destino ya no está conectada.".into()))?.area()
    };
    let inside = target.centered();
    change(hands, guard, window, Some(inside), |hands| hands.place(window.id, inside))?;
    maximize_on(hands, guard, window, target)?;
    raise(hands, guard, kept, window)
}

/// A window is maximized on the screen where it is, so it must have arrived first.
fn maximize_on<H: Hands>(hands: &mut H, guard: &TimerGuard, window: &WindowRef, target: Area) -> Result<()> {
    let desk = hands.look()?;
    let open = desk.window(window)?;
    if desk.home(desk.area(open)).map(Display::area) != Some(target) {
        return Err(PlatformError::Other(format!("La ventana «{}» no se dejó mover de pantalla.", open.title)));
    }
    change(hands, guard, window, Some(target), |hands| hands.maximize(window.id))
}

/// Leaves a window as it was: place, size, maximized or not, and always on top or not.
pub fn restore<H: Hands>(
    hands: &mut H,
    guard: &TimerGuard,
    kept: &Kept,
    window: &WindowRef,
    saved: &Placement,
) -> Result<()> {
    let id = window.id;
    let desk = hands.look()?;
    let open = desk.window(window)?;
    let moved = open.minimized || open.maximized != saved.maximized || !open.frame.close_to(saved.frame);
    if moved {
        let home = desk.home(saved.area).map(Display::area);
        let home = home.ok_or_else(|| {
            PlatformError::Other(format!("La pantalla donde estaba la ventana «{}» ya no está conectada.", open.title))
        })?;
        // It stops being maximized on the right screen, never on the one it remembers.
        let first = if saved.maximized && saved.normal.cut(home) == Some(saved.normal) {
            saved.normal
        } else {
            home.centered()
        };
        change(hands, guard, window, Some(first), |hands| hands.place(id, first))?;
        if saved.maximized {
            maximize_on(hands, guard, window, home)?;
        } else {
            change(hands, guard, window, Some(saved.area), |hands| hands.set_frame(id, saved.frame))?;
        }
    }
    if hands.look()?.window(window)?.topmost != saved.topmost {
        change(hands, guard, window, None, |hands| hands.set_topmost(id, saved.topmost))?;
    }
    kept.remove(id);
    Ok(())
}

#[cfg(test)]
#[path = "desk_tests.rs"]
mod tests;
