//! The rules against windows in memory, with someone moving things in between.

use std::cell::RefCell;

use super::*;
use crate::config::{Config, Owns};
use crate::platform::mock::{display, floating, full_screen, store_app};

const TIMER: u32 = 3;
const TV: u32 = 4;
const JW: u64 = 1;
const SPEAKER: u64 = 2;
const ZOOM: u64 = 3;
const TIMER_WINDOW: u64 = 5;

/// What happens when the app is about to change a window for the nth time.
type Event = Box<dyn Fn(&mut Desk)>;

struct Lab {
    desk: RefCell<Desk>,
    kept: Kept,
    /// Windows that do not answer.
    stuck: Vec<u64>,
    /// Changes allowed before the action counts as failed.
    patience: Option<usize>,
    before_change: Option<(usize, Event)>,
    asked: RefCell<usize>,
    /// Windows that really changed, in order.
    changes: Vec<(&'static str, u64)>,
}

fn guard() -> TimerGuard {
    TimerGuard::new(&Config::simulated(), false).unwrap()
}

fn at(index: u32, x: i32) -> Area {
    Area { x: display(index).x + x, y: 80, width: 900, height: 700 }
}

fn window(id: u64) -> WindowRef {
    WindowRef { id, title: format!("ventana {id}") }
}

impl Lab {
    fn new() -> Self {
        Self::with(vec![
            full_screen(JW, "JW", "JWLibrary", TV),
            full_screen(SPEAKER, "Zoom 2", "Zoom", TV),
            floating(ZOOM, "Zoom", "Zoom", at(1, 40)),
            full_screen(TIMER_WINDOW, "Timer", "Timer (simulado)", TIMER),
        ])
    }

    fn with(windows: Vec<OpenWindow>) -> Self {
        Self {
            desk: RefCell::new(Desk { displays: (1..=4).map(display).collect(), windows, owned: vec![] }),
            kept: Kept::default(),
            stuck: vec![],
            patience: None,
            before_change: None,
            asked: RefCell::new(0),
            changes: vec![],
        }
    }

    fn with_jw_always_on_top() -> Self {
        let mut lab = Self::new();
        lab.window(JW, |jw| jw.topmost = true);
        lab
    }

    fn window(&mut self, id: u64, edit: impl FnOnce(&mut OpenWindow)) {
        edit(self.desk.get_mut().windows.iter_mut().find(|window| window.id == id).unwrap());
    }

    fn open(&self, id: u64) -> OpenWindow {
        self.desk.borrow().window(&window(id)).unwrap().clone()
    }

    fn on_tv(&self) -> u64 {
        self.desk.borrow().shown_on(display(TV).area()).unwrap().id
    }

    fn act(&mut self, act: impl FnOnce(&mut Lab, &TimerGuard, &Kept) -> Result<()>) -> Result<()> {
        let kept = self.kept.clone();
        act(self, &guard(), &kept)
    }

    fn raise(&mut self, id: u64) -> Result<()> {
        self.act(|lab, guard, kept| raise(lab, guard, kept, &window(id)))
    }

    fn move_to(&mut self, id: u64, to: u32) -> Result<()> {
        self.act(|lab, guard, kept| move_to(lab, guard, kept, &window(id), &display(to)))
    }

    fn restore(&mut self, id: u64, saved: &Placement) -> Result<()> {
        self.act(|lab, guard, kept| restore(lab, guard, kept, &window(id), saved))
    }

    fn close_projector(&mut self, id: u64, on: u32) -> Result<()> {
        let pattern = projector_pattern();
        self.act(|lab, guard, _| close_projector(lab, guard, &window(id), &pattern, &display(on)))
    }

    fn rename(&mut self, id: u64) -> Result<()> {
        self.act(|lab, guard, _| rename(lab, guard, &window(id), "Nuevo"))
    }

    fn placement(&self, id: u64) -> Placement {
        self.desk.borrow().placement(&window(id), &self.kept).unwrap()
    }
}

impl Hands for Lab {
    fn look(&self) -> Result<Desk> {
        Ok(self.desk.borrow().clone())
    }

    fn wait_until_ready(&self, window: &WindowRef) -> Result<()> {
        let mut asked = self.asked.borrow_mut();
        if let Some((when, event)) = &self.before_change {
            if when == &*asked {
                event(&mut self.desk.borrow_mut());
            }
        }
        *asked += 1;
        if self.stuck.contains(&window.id) {
            return Err(PlatformError::Other("no responde".into()));
        }
        Ok(())
    }

    fn still_wanted(&self) -> Result<()> {
        if self.patience.is_some_and(|patience| self.changes.len() >= patience) {
            return Err(PlatformError::Other("ya nadie espera".into()));
        }
        Ok(())
    }

    fn set_topmost(&mut self, id: u64, on: bool) -> Result<()> {
        self.changes.push((if on { "up" } else { "down" }, id));
        self.desk.get_mut().set_topmost(id, on)
    }

    fn place(&mut self, id: u64, area: Area) -> Result<()> {
        self.changes.push(("place", id));
        self.desk.get_mut().place(id, area)
    }

    fn maximize(&mut self, id: u64) -> Result<()> {
        self.changes.push(("maximize", id));
        self.desk.get_mut().maximize(id)
    }

    fn set_frame(&mut self, id: u64, frame: Area) -> Result<()> {
        self.changes.push(("frame", id));
        self.desk.get_mut().set_frame(id, frame)
    }

    fn set_title(&mut self, id: u64, title: &str) -> Result<()> {
        self.changes.push(("title", id));
        self.desk.get_mut().set_title(id, title)
    }

    fn close(&mut self, id: u64) -> Result<()> {
        self.changes.push(("close", id));
        self.desk.get_mut().close(id)
    }
}

#[test]
fn only_the_border_of_a_maximized_window_may_stick_out() {
    let timer = display(TIMER).area();
    let lab = Lab::new();
    let speaker = lab.open(SPEAKER);
    assert!(speaker.frame.touches(timer), "the frame alone would look like it touches the timer");
    assert_eq!(lab.desk.borrow().area(&speaker), display(TV).area());

    // The same 8 pixels, but not maximized: those are really there.
    let loose = OpenWindow { bounds: speaker.frame, maximized: false, ..speaker.clone() };
    assert!(lab.desk.borrow().area(&loose).touches(timer));
    // It says that it is maximized, but it covers two screens.
    let wide = OpenWindow { frame: speaker.frame.grown(200), ..speaker };
    assert!(lab.desk.borrow().area(&wide).touches(timer));
}

#[test]
fn raising_changes_which_window_is_seen_and_nothing_else() {
    let mut lab = Lab::new();
    let before = lab.placement(SPEAKER);
    lab.raise(SPEAKER).unwrap();
    assert_eq!((lab.on_tv(), lab.placement(SPEAKER)), (SPEAKER, before));
    assert!(!lab.open(SPEAKER).topmost);
    lab.raise(JW).unwrap();
    assert_eq!(lab.on_tv(), JW);
    assert!(lab.kept.list().is_empty());
}

#[test]
fn a_rival_always_on_top_is_beaten_only_while_needed() {
    let mut lab = Lab::with_jw_always_on_top();
    lab.raise(SPEAKER).unwrap();
    assert_eq!(lab.on_tv(), SPEAKER);
    assert!(lab.open(SPEAKER).topmost, "otherwise JW Library would hide it");
    assert!(!lab.placement(SPEAKER).topmost, "it is not how the window was");

    lab.changes.clear();
    lab.raise(JW).unwrap();
    assert_eq!(lab.on_tv(), JW);
    assert_eq!((lab.open(SPEAKER).topmost, lab.open(JW).topmost), (false, true));
    // The old one goes down after the new one is already above.
    assert_eq!(lab.changes, [("up", JW), ("down", SPEAKER)]);
}

#[test]
fn a_frozen_window_that_stayed_on_top_does_not_stop_the_next_one() {
    let mut lab = Lab::with_jw_always_on_top();
    lab.raise(SPEAKER).unwrap();
    lab.window(JW, |jw| jw.topmost = false);
    lab.stuck = vec![SPEAKER];
    lab.raise(JW).unwrap();
    assert_eq!(lab.on_tv(), JW);

    // Once it answers again, everything goes back to normal.
    lab.stuck.clear();
    lab.raise(JW).unwrap();
    assert_eq!((lab.open(SPEAKER).topmost, lab.open(JW).topmost, lab.on_tv()), (false, false, JW));
    assert!(lab.kept.list().is_empty());
}

#[test]
fn a_reused_window_number_is_left_alone() {
    let mut lab = Lab::with_jw_always_on_top();
    lab.raise(SPEAKER).unwrap();
    lab.window(SPEAKER, |window| window.program = "Otro".into());
    lab.raise(JW).unwrap();
    assert!(lab.open(SPEAKER).topmost);
    assert!(lab.kept.list().is_empty());
}

#[test]
fn moving_and_restoring_leaves_everything_as_it_was() {
    for maximized in [false, true] {
        let mut lab = Lab::new();
        if maximized {
            *lab.desk.get_mut().windows.iter_mut().find(|window| window.id == ZOOM).unwrap() =
                full_screen(ZOOM, "Zoom", "Zoom", 1);
        }
        let saved = lab.placement(ZOOM);
        lab.move_to(ZOOM, TV).unwrap();
        assert_eq!((lab.on_tv(), lab.placement(ZOOM).display, lab.placement(ZOOM).maximized), (ZOOM, TV, true));
        lab.restore(ZOOM, &saved).unwrap();
        assert!(lab.placement(ZOOM).matches(&saved));
        assert_eq!(lab.placement(ZOOM).normal, saved.normal);

        // Already in place: nothing to do.
        lab.changes.clear();
        lab.restore(ZOOM, &saved).unwrap();
        assert!(lab.changes.is_empty());
    }
}

#[test]
fn two_pixels_away_is_the_same_place() {
    let lab = Lab::new();
    let saved = lab.placement(ZOOM);
    let mut near = saved.clone();
    near.frame.x += 2;
    assert!(near.matches(&saved));
    near.frame.x += 1;
    assert!(!near.matches(&saved));
    assert!(!Placement { topmost: true, ..saved.clone() }.matches(&saved));
}

#[test]
fn a_window_cannot_go_back_to_a_screen_that_is_gone() {
    let mut lab = Lab::new();
    let saved = lab.placement(ZOOM);
    lab.move_to(ZOOM, TV).unwrap();
    lab.changes.clear();
    lab.desk.get_mut().displays.remove(0);
    assert!(lab.restore(ZOOM, &saved).is_err());
    assert!(lab.changes.is_empty());
}

/// Every action on every window, with the timer in some way involved.
#[test]
fn nothing_that_touches_the_timer_is_ever_changed() {
    let on_timer = Lab::with(vec![floating(9, "", "x", at(TIMER, 10))]).placement(9);
    let spanning = Area { x: display(TV).x - 100, ..display(TV).area() };
    type Edit = fn(&mut OpenWindow);
    let cases: [(&str, u64, Edit); 4] = [
        ("the timer app, on its screen", TIMER_WINDOW, |_| {}),
        ("the timer app, on the laptop", TIMER_WINDOW, |window| {
            *window = floating(TIMER_WINDOW, "Control", "TIMER (Simulado).exe", at(1, 0));
        }),
        ("another window on its screen", ZOOM, |window| {
            *window = full_screen(ZOOM, "Zoom", "Zoom", TIMER);
        }),
        ("a window of an unknown program", ZOOM, |window| window.program.clear()),
    ];
    for (case, id, edit) in cases {
        let mut lab = Lab::new();
        lab.window(id, edit);
        let saved = Lab::new().placement(JW);
        assert!(lab.raise(id).is_err(), "{case}");
        assert!(lab.move_to(id, TV).is_err(), "{case}");
        assert!(lab.restore(id, &saved).is_err(), "{case}");
        assert!(lab.rename(id).is_err(), "{case}");
        assert_eq!(lab.changes, [], "{case}");
    }

    let mut lab = Lab::new();
    assert!(lab.move_to(ZOOM, TIMER).is_err());
    assert!(lab.restore(ZOOM, &on_timer).is_err());
    assert_eq!(lab.changes, []);
    // Part of it on the TVs and part on the timer.
    lab.window(SPEAKER, |window| *window = floating(SPEAKER, "Zoom 2", "Zoom", spanning));
    assert!(lab.raise(SPEAKER).is_err());
    assert_eq!(lab.changes, []);
}

#[test]
fn a_window_whose_companion_is_on_the_timer_is_not_touched() {
    let mut lab = Lab::new();
    let mut panel = floating(7, "Panel", "Zoom", at(TIMER, 100));
    (panel.owner, panel.root) = (SPEAKER, SPEAKER);
    lab.desk.get_mut().windows.insert(0, panel);
    assert!(lab.raise(SPEAKER).unwrap_err().to_string().contains("Panel"));
    assert_eq!(lab.changes, []);
}

#[test]
fn the_timer_is_checked_before_every_single_change() {
    // The volunteer drags the window to the timer, or plugs a cable, at any moment of the action.
    let events: [fn() -> Event; 2] = [
        || {
            Box::new(|desk| {
                for window in desk.windows.iter_mut().filter(|window| window.id == ZOOM) {
                    *window = floating(ZOOM, "Zoom", "Zoom", at(TIMER, 50));
                }
            })
        },
        || Box::new(|desk| desk.displays.retain(|display| display.index != TIMER)),
    ];
    let mut complete = Lab::new();
    complete.move_to(ZOOM, TV).unwrap();
    let total = complete.changes.len();
    assert_eq!(total, 4, "place, maximize, up and down");
    for event in events {
        for when in 0..total {
            let mut lab = Lab::new();
            lab.before_change = Some((when, event()));
            assert!(lab.move_to(ZOOM, TV).is_err());
            assert_eq!(lab.changes.len(), when, "nothing may change after that");
        }
    }
}

#[test]
fn without_knowing_the_timer_nothing_moves() {
    let change = |edit: fn(&mut Config)| {
        let mut config = Config::simulated();
        edit(&mut config);
        config
    };
    let no_screen = change(|config| config.displays.monitors.timer.clear());
    let no_program = change(|config| config.timer.program = " ".into());
    let absent = change(|config| {
        config.displays.monitors.timer.clear();
        config.timer = crate::config::TimerConfig { program: String::new(), absent: true };
    });
    for config in [&no_screen, &no_program, &Config::default()] {
        assert!(TimerGuard::new(config, true).is_err());
    }
    assert!(TimerGuard::new(&absent, false).is_err(), "only the trial app accepts it");

    let mut lab = Lab::new();
    lab.act(|lab, _, kept| raise(lab, &TimerGuard::new(&absent, true)?, kept, &window(SPEAKER))).unwrap();
    assert_eq!(lab.on_tv(), SPEAKER);

    // Configured, but unplugged: any screen could be the timer.
    let mut lab = Lab::new();
    lab.desk.get_mut().displays.retain(|display| display.index != TIMER);
    assert!(lab.raise(SPEAKER).is_err());
    assert_eq!(lab.changes, []);
}

#[test]
fn a_frozen_window_is_not_changed() {
    let mut lab = Lab::new();
    lab.stuck = vec![SPEAKER, ZOOM];
    assert!(lab.raise(SPEAKER).is_err());
    assert!(lab.move_to(ZOOM, TV).is_err());
    assert!(lab.rename(SPEAKER).is_err());
    assert_eq!((lab.on_tv(), lab.changes.len()), (JW, 0));
}

#[test]
fn an_action_given_up_does_nothing_more() {
    for patience in 0..4 {
        let mut lab = Lab::new();
        lab.patience = Some(patience);
        assert!(lab.move_to(ZOOM, TV).is_err());
        assert_eq!(lab.changes.len(), patience);
    }
}

#[test]
fn minimized_windows_are_explained() {
    let mut lab = Lab::new();
    lab.window(SPEAKER, |window| window.minimized = true);
    let expected = Err(PlatformError::WindowMinimized("Zoom 2".into()));
    assert_eq!(lab.raise(SPEAKER), expected);
    assert_eq!(lab.move_to(SPEAKER, 1), expected);
    assert_eq!(lab.desk.borrow().placement(&window(SPEAKER), &lab.kept).map(|_| ()), expected);
}

#[test]
fn what_is_seen_on_the_tvs_ignores_what_nobody_notices() {
    let mut lab = Lab::new();
    let over = |id, class: &str| OpenWindow { class_name: class.into(), ..full_screen(id, "x", "x", TV) };
    let windows = &mut lab.desk.get_mut().windows;
    windows.insert(0, over(20, "Shell_SecondaryTrayWnd"));
    windows.insert(0, OpenWindow { overlay: true, ..over(21, "Overlay") });
    windows.insert(0, OpenWindow { own: true, ..over(22, "Tauri") });
    windows.insert(0, OpenWindow { minimized: true, ..over(23, "Otra") });
    windows.insert(0, floating(24, "Aviso", "x", Area { width: 300, height: 120, ..at(TV, 10) }));
    assert_eq!(lab.on_tv(), JW);

    // A toolbar of the window counts as the window itself.
    let bar = OpenWindow { owner: JW, root: JW, ..floating(25, "Barra", "JWLibrary", at(TV, 10)) };
    lab.desk.get_mut().windows.insert(0, bar);
    assert_eq!(lab.on_tv(), JW);
    lab.desk.get_mut().windows.insert(0, floating(26, "Otra", "x", at(TV, 10)));
    assert_eq!(lab.on_tv(), 26);
}

#[test]
fn windows_are_recognized_by_every_field_that_is_filled() {
    let lab = Lab::new();
    let desk = lab.desk.borrow();
    let find = |title: &str, process: &str, class_name: &str| {
        let pattern =
            WindowPattern { title: title.into(), process: process.into(), class_name: class_name.into(), owns: None };
        desk.find(&pattern).map(|found| found.map(|window| window.id))
    };
    assert_eq!(find("zoom 2", "ZOOM.exe", ""), Ok(Some(SPEAKER)));
    assert_eq!(find("", "JWLibrary", "simul"), Ok(Some(JW)));
    assert_eq!(find("", "JWLib", ""), Ok(None), "the program must be the same one");
    assert_eq!(find("zoom 2", "JWLibrary", ""), Ok(None));
    assert_eq!(find(" ", "", ""), Ok(None));
    assert!(find("", "Zoom", "").unwrap_err().to_string().contains("Hay 2 ventanas"));
}

#[test]
fn renaming_changes_only_the_title() {
    let mut lab = Lab::new();
    let before = lab.desk.borrow().clone();
    lab.rename(SPEAKER).unwrap();
    assert_eq!(lab.changes, [("title", SPEAKER)]);
    assert_eq!(lab.open(SPEAKER).title, "Nuevo");
    lab.window(SPEAKER, |window| window.title = "Zoom 2".into());
    assert_eq!(lab.desk.borrow().windows, before.windows);
}

#[test]
fn equal_windows_are_told_apart_by_the_toolbar() {
    let mut lab = Lab::new();
    for id in [ZOOM, SPEAKER] {
        lab.window(id, |window| (window.title, window.class_name) = ("Reunión".into(), "Meeting".into()));
    }
    let find = |lab: &Lab, expected| {
        let owns = Some(Owns { class_name: "Toolbar".into(), expected });
        let pattern =
            WindowPattern { process: "Zoom".into(), class_name: "Meeting".into(), owns, ..Default::default() };
        lab.desk.borrow().find(&pattern).map(|found| found.map(|window| window.id))
    };
    // The toolbar is hidden, so it is only in the list of owners. Others own things too.
    lab.desk.get_mut().owned = vec![(SPEAKER, "Tooltip".into()), (ZOOM, "Toolbar".into()), (JW, "Toolbar".into())];
    assert_eq!((find(&lab, true), find(&lab, false)), (Ok(Some(ZOOM)), Ok(Some(SPEAKER))));

    lab.desk.get_mut().owned.clear();
    assert_eq!(find(&lab, true), Ok(None));
    assert!(matches!(find(&lab, false), Err(PlatformError::SeveralWindows { count: 2, .. })));
}

const JW_MAIN: u64 = 7;
const TELES: &str = "JW Library - Teles";

/// Both windows of JW Library as Windows shows them: equal, one on the TVs and the other elsewhere.
fn jw_lab() -> Lab {
    let mut lab = Lab::new();
    let equal = |window| OpenWindow { class_name: "ApplicationFrameWindow".into(), ..store_app(window) };
    let windows = &mut lab.desk.get_mut().windows;
    windows.retain(|window| window.id != JW);
    windows.push(equal(floating(JW_MAIN, "JW Library", "JWLibrary", at(2, 40))));
    windows.push(equal(full_screen(JW, "JW Library", "JWLibrary", TV)));
    lab
}

/// What Windows says of a minimized one: no program and nothing inside.
fn minimize(window: &mut OpenWindow) {
    (window.minimized, window.program, window.inner) = (true, String::new(), None);
}

fn find_media(lab: &Lab, chosen_title: &str) -> Result<Option<u64>> {
    let pattern = WindowPattern {
        title: chosen_title.into(),
        process: "JWLibrary".into(),
        class_name: "ApplicationFrameWindow".into(),
        owns: None,
    };
    lab.desk.borrow().find_media(&pattern, TELES, &display(TV)).map(|found| found.map(|media| media.window.id))
}

#[test]
fn the_jw_window_for_the_tvs_is_the_only_one_on_them() {
    type Edit = fn(&mut Lab);
    type Expected = std::result::Result<Option<u64>, &'static str>;
    let cases: [(&str, Edit, Expected); 11] = [
        ("one on each screen", |_| {}, Ok(Some(JW))),
        ("the main one minimized", |lab| lab.window(JW_MAIN, minimize), Ok(Some(JW))),
        ("already with its title", |lab| lab.window(JW, |jw| jw.title = TELES.into()), Ok(Some(JW))),
        ("not on the TVs", |lab| lab.window(JW, |jw| jw.frame = at(1, 0)), Ok(None)),
        ("minimized itself", |lab| lab.window(JW, minimize), Ok(None)),
        ("closed", |lab| lab.desk.get_mut().windows.retain(|window| window.id != JW), Ok(None)),
        ("both on the TVs", |lab| lab.window(JW_MAIN, |main| main.bounds = at(TV, 0)), Err("Hay 2 ventanas")),
        (
            "only one, on the TVs",
            |lab| lab.desk.get_mut().windows.retain(|window| window.id != JW_MAIN),
            Err("Solo hay una"),
        ),
        ("swapped after naming it", |lab| lab.window(JW_MAIN, |main| main.title = TELES.into()), Err("ya se llama")),
        (
            "another Store app minimized is not the main one",
            |lab| {
                lab.window(JW_MAIN, minimize);
                lab.window(JW_MAIN, |other| other.title = "Calculadora".into());
            },
            Err("Solo hay una"),
        ),
        ("the TVs are off", |lab| lab.desk.get_mut().displays.retain(|screen| screen.index != TV), Err("conectada")),
    ];
    for (case, edit, expected) in cases {
        // Whichever title it had when it was chosen in Settings.
        for chosen in ["JW Library", TELES] {
            let mut lab = jw_lab();
            edit(&mut lab);
            match (find_media(&lab, chosen), &expected) {
                (Err(error), Err(part)) => assert!(error.to_string().contains(part), "{case}: {error}"),
                (found, expected) => assert_eq!(found.ok(), expected.ok(), "{case}, {chosen}"),
            }
        }
    }
}

#[test]
fn a_store_app_gets_the_title_in_its_frame_and_inside() {
    let mut lab = jw_lab();
    let before = lab.open(JW_MAIN);
    lab.rename(JW).unwrap();
    let inner = JW + 100;
    assert_eq!(lab.changes, [("title", JW), ("title", inner)]);
    let renamed = lab.open(JW);
    assert_eq!((renamed.title.as_str(), renamed.inner.unwrap().title.as_str()), ("Nuevo", "Nuevo"));
    assert_eq!(lab.open(JW_MAIN), before);

    // The window inside belongs to another program, which may be the frozen one.
    let mut lab = jw_lab();
    lab.stuck = vec![inner];
    assert!(lab.rename(JW).is_err());
    assert_eq!(lab.changes, [("title", JW)]);
}

#[test]
fn a_chosen_window_is_recognized_again() {
    let mut lab = Lab::new();
    lab.window(ZOOM, |window| window.title = "Reunión".into());
    lab.window(JW, |window| window.class_name = "HwndWrapper[App;;0f1e]".into());
    lab.desk.get_mut().windows.push(OpenWindow { own: true, ..floating(30, "Control AV", "app", at(1, 0)) });
    let desk = lab.desk.borrow();
    let choices = desk.choices();
    assert_eq!(choices.len(), 4, "everything but the app itself");
    for choice in &choices {
        assert!(desk.find(&choice.pattern).unwrap().is_some());
    }
    assert_eq!(choices[0].pattern.class_name, "", "it would be another one next time");
    assert_eq!((choices[0].display, choices[0].always_on_top), (Some(TV), false));
}

const PROJECTOR: u64 = 6;
const OBS: u64 = 7;

fn projector_pattern() -> WindowPattern {
    WindowPattern { title: "Proyector".into(), process: "obs64".into(), ..Default::default() }
}

/// A projector on the TVs and the main window of OBS, maximized on the AV monitor.
fn with_obs() -> Lab {
    let mut windows = vec![
        OpenWindow { topmost: true, ..floating(PROJECTOR, "Proyector - Fuente: Teles", "obs64", display(TV).area()) },
        full_screen(OBS, "OBS 32.1.1 - Perfil: Sin Título", "obs64", 2),
    ];
    windows.extend(Lab::new().desk.into_inner().windows);
    Lab::with(windows)
}

#[test]
fn the_projector_is_found_by_program_title_and_the_whole_screen() {
    let lab = with_obs();
    let desk = lab.desk.borrow();
    let projector = lab.open(PROJECTOR);
    assert!(desk.is_projector(&projector, &projector_pattern(), display(TV).area()));
    assert!(!desk.is_projector(&projector, &projector_pattern(), display(2).area()), "another screen");
    let other_program = WindowPattern { process: "Zoom".into(), ..projector_pattern() };
    assert!(!desk.is_projector(&projector, &other_program, display(TV).area()));
    let any_title = WindowPattern { title: String::new(), ..projector_pattern() };
    assert!(!desk.is_projector(&projector, &any_title, display(TV).area()), "it needs both");
    let half = OpenWindow { bounds: Area { width: 960, ..display(TV).area() }, ..projector };
    assert!(!desk.is_projector(&half, &projector_pattern(), display(TV).area()));
    assert_eq!(desk.find_all(&WindowPattern { process: "obs64".into(), ..Default::default() }).len(), 2);
}

#[test]
fn closing_the_projector_never_closes_anything_else() {
    let mut lab = with_obs();
    // The main window of OBS, maximized on the TVs, is still not a projector.
    lab.window(OBS, |obs| obs.title = "Proyector de pruebas".into());
    let mut on_tv = with_obs();
    on_tv.window(OBS, |obs| *obs = full_screen(OBS, "Proyector de pruebas", "obs64", TV));
    assert!(on_tv.close_projector(OBS, TV).is_err());
    assert!(lab.close_projector(OBS, 2).is_err());
    assert!(lab.close_projector(PROJECTOR, 2).is_err(), "not the screen it was asked for");
    assert!(lab.changes.is_empty() && on_tv.changes.is_empty());

    lab.close_projector(PROJECTOR, TV).unwrap();
    assert_eq!(lab.changes, [("close", PROJECTOR)]);
    assert_eq!(lab.on_tv(), JW);
    // Closed in between: nothing to do.
    lab.close_projector(PROJECTOR, TV).unwrap();
    assert_eq!(lab.changes.len(), 1);
}

#[test]
fn the_projector_is_not_closed_if_it_changed_or_touches_the_timer() {
    let mut lab = with_obs();
    lab.window(PROJECTOR, |projector| projector.title = "Otra".into());
    assert!(lab.close_projector(PROJECTOR, TV).is_err());

    let mut lab = with_obs();
    lab.window(PROJECTOR, |projector| projector.program = "Timer (simulado)".into());
    let pattern = WindowPattern { process: "Timer (simulado)".into(), ..projector_pattern() };
    let refused = lab.act(|lab, guard, _| close_projector(lab, guard, &window(PROJECTOR), &pattern, &display(TV)));
    assert!(refused.unwrap_err().to_string().contains("timer"));

    let mut lab = with_obs();
    lab.stuck = vec![PROJECTOR];
    assert!(lab.close_projector(PROJECTOR, TV).is_err());
    assert!(lab.changes.is_empty());
}

const PANEL: u64 = 8;
const MENU: u64 = 9;
const MENU_CLASS: &str = "WCN_ModelessWnd";

/// The participants panel on the AV monitor with the menu of a participant open next to it.
fn with_menu() -> Lab {
    let mut windows = vec![
        OpenWindow {
            owner: PANEL,
            topmost: true,
            class_name: MENU_CLASS.into(),
            ..floating(MENU, "", "Zoom", Area { x: display(2).x + 600, y: 300, width: 290, height: 340 })
        },
        floating(PANEL, "Participantes (4)", "Zoom", at(2, 300)),
    ];
    windows.extend(Lab::new().desk.into_inner().windows);
    Lab::with(windows)
}

impl Lab {
    fn close_menu(&mut self, menu: u64, owner: u64) -> Result<()> {
        self.act(|lab, guard, _| close_menu(lab, guard, &window(menu), &window(owner), MENU_CLASS))
    }
}

#[test]
fn the_menus_of_a_window_are_found_by_owner_and_class() {
    let lab = with_menu();
    let desk = lab.desk.borrow();
    assert_eq!(desk.owned_by(PANEL, MENU_CLASS), [WindowRef { id: MENU, title: String::new() }]);
    assert_eq!(desk.owned_by(PANEL, "wcn_modelesswnd").len(), 1, "Windows does not mind uppercase in classes");
    assert!(desk.owned_by(ZOOM, MENU_CLASS).is_empty(), "a menu of another window");
    assert!(desk.owned_by(PANEL, "Otra").is_empty());
    assert!(desk.owned_by(PANEL, " ").is_empty(), "without a class nothing is a menu");
}

#[test]
fn closing_a_menu_never_closes_anything_else() {
    let mut lab = with_menu();
    assert!(lab.close_menu(PANEL, PANEL).is_err(), "the panel is not its own menu");
    assert!(lab.close_menu(MENU, ZOOM).is_err(), "not the owner it was asked for");
    assert!(lab.changes.is_empty());

    lab.close_menu(MENU, PANEL).unwrap();
    assert_eq!(lab.changes, [("close", MENU)]);
    // Closed in between, by Zoom: nothing to do.
    lab.close_menu(MENU, PANEL).unwrap();
    assert_eq!(lab.changes.len(), 1);

    let mut stuck = with_menu();
    stuck.stuck = vec![MENU];
    assert!(stuck.close_menu(MENU, PANEL).is_err());
    let mut on_timer = with_menu();
    on_timer.window(MENU, |menu| (menu.frame, menu.bounds) = (at(TIMER, 10), at(TIMER, 10)));
    assert!(on_timer.close_menu(MENU, PANEL).unwrap_err().to_string().contains("timer"));
    assert!(stuck.changes.is_empty() && on_timer.changes.is_empty());
}
