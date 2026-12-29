//! Invented panels with the shape of the ones read on the laptops in `docs/diagnostico/`, which stay out
//! of the repository. The names are made up.

use std::path::Path;
use std::time::Duration;

use super::*;
use crate::platform::desk::Area;
use crate::platform::mock::{display, MockSystem};
use crate::platform::ZoomController;

fn node(kind: Kind, name: &str, children: Vec<Node>) -> Node {
    Node { kind, name: name.into(), enabled: true, children }
}

fn pane(children: Vec<Node>) -> Node {
    node(Kind::Other, "", children)
}

fn text(name: &str) -> Node {
    node(Kind::Text, name, vec![])
}

fn button(name: &str) -> Node {
    node(Kind::Button, name, vec![])
}

#[derive(Clone, Copy)]
struct Row<'a> {
    name: &'a str,
    /// What Zoom adds after the name, like "(Anfitrión, yo)".
    role: Option<&'a str>,
    /// What the row says of the camera.
    says_on: bool,
    /// Whether it has the button "Detener vídeo".
    stop_button: bool,
}

fn person(name: &str) -> Row<'_> {
    Row { name, role: None, says_on: false, stop_button: false }
}

impl<'a> Row<'a> {
    fn role(self, role: &'a str) -> Self {
        Self { role: Some(role), ..self }
    }

    fn camera(self, on: bool) -> Self {
        Self { says_on: on, stop_button: on, ..self }
    }

    fn node(self) -> Node {
        let video = if self.says_on { "Vídeo activado" } else { "Vídeo desactivado" };
        let role = self.role.map(|role| format!(", {role}")).unwrap_or_default();
        let said = format!(
            "{}{role}, Audio de la computadora silenciado,{video}, Pulse Tab para acceder a más opciones",
            self.name
        );
        let mut names = vec![text(self.name)];
        names.extend(self.role.map(text));
        let camera_button = match (self.stop_button, self.role.is_some_and(|role| role.contains("yo"))) {
            (true, _) => "Detener vídeo",
            (false, true) => "Iniciar vídeo",
            (false, false) => "Solicitar inicio de vídeo",
        };
        node(
            Kind::ListItem,
            &said,
            vec![pane(vec![
                pane(vec![button(&format!("{} Perfil", self.name))]),
                pane(vec![pane(names)]),
                button("Solicitar para reactivar audio"),
                button(camera_button),
                node(Kind::SplitButton, &format!("Más opciones para {}", self.name), vec![]),
            ])],
        )
    }
}

fn header(name: &str) -> Node {
    node(Kind::ListItem, &format!("{name}, Expandido"), vec![pane(vec![text(name), text(""), pane(vec![])])])
}

fn waiting(name: &str) -> Node {
    node(
        Kind::ListItem,
        &format!("{name}, Pulse la barra espaciadora para admitir"),
        vec![pane(vec![pane(vec![pane(vec![])]), pane(vec![pane(vec![text(name)])])])],
    )
}

/// The detached panel: the list, the reactions and the buttons for everybody.
fn panel(rows: Vec<Node>) -> Node {
    let list = node(Kind::List, "Lista de participantes, utilice las teclas de dirección para navegar", rows);
    let reactions = node(Kind::List, "Reacción", vec![pane(vec![pane(vec![text(""), text("1")])])]);
    let buttons = pane(vec![
        button("Invitar (Alt+I)"),
        button("Silenciar a todos (Alt+M)"),
        node(Kind::SplitButton, "Más opciones para administrar todos los participantes", vec![]),
    ]);
    let title = node(Kind::Other, "Participantes (3)", vec![button("Minimizar"), button("Cerrar")]);
    node(Kind::Other, "Participantes (3)", vec![title, pane(vec![pane(vec![list, reactions, buttons])])])
}

fn read(rows: &[Row]) -> Vec<Participant> {
    participants(&panel(rows.iter().map(|row| row.node()).collect()), &ZoomConfig::default()).unwrap()
}

/// Name, whether it is this laptop and whether the camera is on, of the ones without doubts.
fn summary(people: &[Participant]) -> Vec<(&str, bool, bool)> {
    people.iter().map(|person| (person.name.as_str(), person.me, person.video_on)).collect()
}

#[test]
fn reads_every_participant_with_its_camera_and_finds_this_laptop() {
    let people = read(&[
        person("Sala Norte").role("(Anfitrión, yo)"),
        person("Rosa Pineda"),
        person("Sala Norte 2").role("(Coanfitrión)").camera(true),
        person("Laptop Ruiz"),
    ]);
    assert_eq!(
        summary(&people),
        [
            ("Sala Norte", true, false),
            ("Rosa Pineda", false, false),
            ("Sala Norte 2", false, true),
            ("Laptop Ruiz", false, false)
        ]
    );
    assert!(people.iter().all(|person| person.doubt.is_none() && person.id == person.name));
}

#[test]
fn leaves_out_headers_the_waiting_room_and_the_button_for_everybody() {
    let rows = vec![
        header("Sala de espera (1)"),
        waiting("Teléfono de alguien"),
        header("Unido (2)"),
        person("Sala Norte").role("(Anfitrión, yo)").camera(true).node(),
        person("Celular Ruiz").camera(true).node(),
    ];
    let people = participants(&panel(rows), &ZoomConfig::default()).unwrap();
    assert_eq!(summary(&people), [("Sala Norte", true, true), ("Celular Ruiz", false, true)]);
}

#[test]
fn camera_readings_that_disagree_are_a_doubt_and_count_as_off() {
    let mut says_on = person("Rosa Pineda").camera(true);
    says_on.stop_button = false;
    let mut says_off = person("Luis Prado");
    says_off.stop_button = true;
    let people = read(&[says_on, says_off, person("Eva Solís").camera(true)]);
    assert_eq!(
        summary(&people),
        [("Rosa Pineda", false, false), ("Luis Prado", false, false), ("Eva Solís", false, true)]
    );
    assert!(people[0].doubt.as_ref().unwrap().contains("no tiene el botón «Detener vídeo»"));
    assert!(people[1].doubt.as_ref().unwrap().contains("«Vídeo desactivado», pero tiene"));
    assert_eq!(people[2].doubt, None);
}

#[test]
fn a_row_that_does_not_say_how_the_camera_is_is_a_doubt() {
    let mut row = person("Rosa Pineda").node();
    row.name = "Rosa Pineda, Pulse Tab para acceder a más opciones".into();
    let people = participants(&panel(vec![row]), &ZoomConfig::default()).unwrap();
    assert!(!people[0].video_on);
    assert!(people[0].doubt.as_ref().unwrap().contains("no dice"));
}

#[test]
fn repeated_names_are_a_doubt_only_for_those_people() {
    let people = read(&[
        person("Sala Norte").role("(Anfitrión, yo)").camera(true),
        person("iPhone").camera(true),
        person("iPhone"),
        person("Rosa Pineda").camera(true),
    ]);
    let doubted: Vec<bool> = people.iter().map(|person| person.doubt.is_some()).collect();
    assert_eq!(doubted, [false, true, true, false]);
    assert!(!people[1].video_on, "a doubted camera never counts as on");
    assert!(people[2].doubt.as_ref().unwrap().contains("mismo nombre"));
}

#[test]
fn the_name_comes_from_the_text_and_must_match_its_menu() {
    let mut row = person("Rosa Pineda").node();
    row.children[0].children[4].name = "Más opciones para Rosa P.".into();
    let people = participants(&panel(vec![row]), &ZoomConfig::default()).unwrap();
    assert_eq!(people[0].name, "Rosa P.", "the menu is what the app will open");
    assert!(people[0].doubt.as_ref().unwrap().contains("«Rosa Pineda»"));
}

#[test]
fn texts_before_the_name_do_not_confuse_it() {
    // MSAA shows more than UI Automation, like the initials of the picture or the name twice.
    let mut row = person("Rosa Pineda").role("(Anfitrión, yo)").camera(true).node();
    row.children.insert(0, pane(vec![text("RP"), text("Rosa Pineda"), text("yo")]));
    let mut other = person("yo").node();
    other.children.insert(0, text("yo"));
    let people = participants(&panel(vec![row, other]), &ZoomConfig::default()).unwrap();
    assert_eq!(summary(&people), [("Rosa Pineda", true, true), ("yo", false, false)]);
    assert!(people.iter().all(|person| person.doubt.is_none()));
}

#[test]
fn a_panel_without_anybody_says_what_it_has_but_no_names() {
    let mut row = person("Rosa Pineda").node();
    row.kind = Kind::Other;
    let error = nobody_recognized(&panel(vec![row]), "10>33>20>43").to_string();
    assert!(error.contains("2 listas, 0 filas") && error.contains("2 botones de menú, ruta 10>33>20>43"), "{error}");
    assert!(!error.contains("Rosa"), "{error}");
}

#[test]
fn only_the_mark_after_the_name_is_this_laptop() {
    let people = read(&[
        person("yo"),
        person("Sala Norte").role("(Coanfitrión, YO)"),
        person("Sala Sur").role("(Anfitrión)"),
        person("Sala Este").role("(yo)"),
    ]);
    let me: Vec<bool> = people.iter().map(|person| person.me).collect();
    assert_eq!(me, [false, true, false, true]);
}

#[test]
fn a_mark_that_the_row_does_not_say_is_not_this_laptop() {
    // Read on a laptop: Zoom showed one mark and MSAA gave it in the rows of other people too.
    let stale = |row: Row| {
        let mut row = row.node();
        row.children[0].children[1].children[0].children.push(text("(Anfitrión, yo)"));
        row
    };
    let rows = vec![
        person("Sala Norte").role("(Anfitrión, yo)").camera(true).node(),
        stale(person("Rosa Pineda")),
        stale(person("Tablet Ruiz").role("(Coanfitrión)").camera(true)),
        stale(person("Ana (yo)")),
        person("Luis Prado").node(),
    ];
    let people = participants(&panel(rows), &ZoomConfig::default()).unwrap();
    assert_eq!(
        summary(&people),
        [
            ("Sala Norte", true, true),
            ("Rosa Pineda", false, false),
            ("Tablet Ruiz", false, true),
            ("Ana (yo)", false, false),
            ("Luis Prado", false, false)
        ]
    );
    assert!(people.iter().all(|person| person.doubt.is_none()));
}

#[test]
fn commas_and_camera_words_in_a_name_do_not_confuse_it() {
    let people = read(&[person("Vídeo activado").camera(false), person("Ana, de Lima").camera(true)]);
    assert_eq!(summary(&people), [("Vídeo activado", false, false), ("Ana, de Lima", false, true)]);
    assert!(people.iter().all(|person| person.doubt.is_none()));
}

#[test]
fn the_texts_come_from_the_settings() {
    let texts =
        ZoomConfig { more_options: "More options for".into(), video_on: "Video on".into(), ..ZoomConfig::default() };
    let mut row = person("Rosa Pineda").camera(true).node();
    row.name = row.name.replace("Vídeo activado", "Video on");
    row.children[0].children[4].name = "More options for Rosa Pineda".into();
    let people = participants(&panel(vec![row, person("Luis Prado").node()]), &texts).unwrap();
    assert_eq!(summary(&people), [("Rosa Pineda", false, true)]);

    let empty = ZoomConfig { me_marker: " ".into(), ..ZoomConfig::default() };
    let error = participants(&panel(vec![]), &empty).unwrap_err().to_string();
    assert!(error.contains("marca de esta laptop"), "{error}");
}

#[test]
fn the_meeting_is_any_meeting_window_of_zoom() {
    let config = Config::simulated();
    let pattern = meeting_pattern(&config).unwrap();
    assert_eq!(pattern.owns, None);
    assert_eq!(pattern.class_name, config.windows.zoom_main.class_name);
    assert!(meeting_pattern(&Config::default()).is_err());
}

fn on(index: u32, x: i32, width: i32) -> Area {
    Area { x: display(index).x + x, y: 100, width, height: 500 }
}

#[test]
fn the_count_is_not_part_of_the_title() {
    assert_eq!(split_count("Participantes (52)"), ("Participantes", Some(52)));
    for title in ["Participantes", "Participantes (simulado)", "Participantes ()", ""] {
        assert_eq!(split_count(title), (title, None));
    }
    // One saved with the number of another day still finds the panel.
    let mut config = Config::simulated();
    config.windows.zoom_participants.title = "Participantes (3)".into();
    assert_eq!(config.windows.pattern(WindowRole::ZoomParticipants).title, "Participantes");
}

#[tokio::test]
async fn the_panel_is_never_used_on_the_tvs_or_the_timer() {
    let mock = MockSystem::new(Duration::ZERO);
    let config = Config::simulated();
    let find = || locate(mock.as_ref(), mock.as_ref(), &config, false);
    assert_eq!(find().await.unwrap().title, "Participantes (simulado)");

    for (area, what) in [(on(4, 100, 400), "las teles"), (on(3, 100, 400), "el timer"), (on(3, 1700, 400), "las teles")]
    {
        mock.move_panel(area, false);
        let error = find().await.unwrap_err().to_string();
        assert!(error.contains(what), "{error}");
    }
    mock.move_panel(on(2, 100, 400), true);
    assert!(matches!(find().await, Err(PlatformError::WindowMinimized(_))));

    // The volunteer reads the panel only through these rules.
    mock.move_panel(on(4, 100, 400), false);
    assert!(mock.participants(&config).await.is_err());
}

#[tokio::test]
async fn without_a_timer_only_the_tvs_are_refused() {
    let mock = MockSystem::new(Duration::ZERO);
    let mut config = Config::simulated();
    config.displays.monitors.timer.clear();
    mock.move_panel(on(3, 100, 400), false);
    assert!(locate(mock.as_ref(), mock.as_ref(), &config, false).await.unwrap_err().to_string().contains("timer"));
    config.timer = crate::config::TimerConfig { program: String::new(), absent: true };
    assert!(locate(mock.as_ref(), mock.as_ref(), &config, true).await.is_ok());
}

/// The windows of this class read on the laptops, when they are on this computer. They are not in
/// the repository.
pub fn real_trees(class: &str) -> Vec<(String, Node)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/diagnostico");
    let mut files = Vec::new();
    let mut pending = vec![dir];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.file_name().is_some_and(|name| name == "zoom-uia.txt") {
                files.push(path);
            }
        }
    }
    let mut panels = Vec::new();
    for file in files {
        let content = std::fs::read_to_string(&file).unwrap();
        // Each window starts with a line of "=" and its tree starts at the first line without indent.
        for block in content.split("\nVENTANA ").skip(1) {
            if !block.lines().next().unwrap_or("").contains(&format!("class=\"{class}\"")) {
                continue;
            }
            let lines: Vec<(usize, Node)> = block
                .lines()
                .filter_map(|line| {
                    let indent = line.len() - line.trim_start().len();
                    let line = line.trim_start().strip_prefix('[')?;
                    let (kind, rest) = line.split_once("] name=\"")?;
                    let (name, rest) = rest.split_once("\" automationId=")?;
                    let kind = match kind {
                        "List" => Kind::List,
                        "ListItem" => Kind::ListItem,
                        "Text" => Kind::Text,
                        "Button" => Kind::Button,
                        "SplitButton" => Kind::SplitButton,
                        "MenuItem" => Kind::MenuItem,
                        _ => Kind::Other,
                    };
                    Some((
                        indent / 2,
                        Node { kind, name: name.into(), enabled: rest.contains(" enabled=yes "), children: vec![] },
                    ))
                })
                .collect();
            let mut stack: Vec<Node> = Vec::new();
            let mut depths: Vec<usize> = Vec::new();
            for (depth, node) in lines {
                while depths.last().is_some_and(|last| *last >= depth) {
                    let child = stack.pop().unwrap();
                    depths.pop();
                    stack.last_mut().unwrap().children.push(child);
                }
                stack.push(node);
                depths.push(depth);
            }
            while stack.len() > 1 {
                let child = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(child);
            }
            panels.extend(stack.pop().map(|root| (file.display().to_string(), root)));
        }
    }
    panels
}

#[test]
fn the_real_panels_read_on_the_laptops_follow_the_rules() {
    for (file, panel) in real_trees("ZPlistPopupContainerWndClass") {
        let people = participants(&panel, &ZoomConfig::default()).unwrap();
        let me = people.iter().filter(|person| person.me).count();
        let doubts = people.iter().filter(|person| person.doubt.is_some()).count();
        let cameras = people.iter().filter(|person| person.video_on).count();
        println!("{file}: {} participantes, {me} propio, {cameras} cámaras, {doubts} dudas", people.len());
        assert!(!people.is_empty(), "{file}");
        assert_eq!(me, 1, "{file}");
        assert_eq!(doubts, 0, "{file}");
    }
}
