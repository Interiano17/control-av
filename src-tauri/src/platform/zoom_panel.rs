//! How the participants panel of Zoom is read. Zoom gives no identifiers, so everything is found by
//! the type of each element, where it is and its text. The real reading turns MSAA or UI Automation
//! into a `Node` tree, and these rules, tested with invented trees, decide what it means.

// Only the real Zoom reads a tree. Elsewhere the rules are still built, to be tested.
#![cfg_attr(not(all(windows, feature = "real-equipment")), allow(dead_code))]

use crate::config::{Config, WindowPattern, WindowRole, ZoomConfig};
use crate::platform::desk::Area;
use crate::platform::{
    Display, Displays, Participant, ParticipantList, PlatformError, Result, WindowManager, WindowRef,
};

/// The types of element that matter. The rest are `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    List,
    ListItem,
    Text,
    Button,
    SplitButton,
    /// An option of the menu of a participant.
    MenuItem,
    Other,
}

/// One element of the panel, with what Windows says of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub kind: Kind,
    pub name: String,
    pub enabled: bool,
    pub children: Vec<Node>,
}

fn other(message: impl Into<String>) -> PlatformError {
    PlatformError::Other(message.into())
}

/// "Participantes (52)" gives "Participantes" and 52: the number changes when somebody comes or goes.
pub fn split_count(title: &str) -> (&str, Option<usize>) {
    let title = title.trim();
    let parts = title.strip_suffix(')').and_then(|rest| rest.rsplit_once('('));
    match parts.and_then(|(name, count)| Some((name.trim_end(), count.trim().parse().ok()?))) {
        Some((name, count)) => (name, Some(count)),
        None => (title, None),
    }
}

/// Any meeting window of Zoom, the main one or the second one.
pub fn meeting_pattern(config: &Config) -> Result<WindowPattern> {
    let pattern = WindowPattern { owns: None, ..config.windows.pattern(WindowRole::ZoomMain) };
    if pattern.is_empty() {
        return Err(other(format!("Falta indicar en Configuración: {}.", WindowRole::ZoomMain.label())));
    }
    Ok(pattern)
}

/// The screens where the app never uses Zoom, with how to name them after "la pantalla". `trial` is whether this build
/// lets a computer have no timer.
pub fn forbidden_screens(screens: &[Display], config: &Config, trial: bool) -> Result<Vec<(Display, &'static str)>> {
    let mut forbidden = vec![(config.displays.find_tv(screens)?, "de las teles")];
    if !(trial && config.timer.absent) {
        forbidden.push((config.displays.find_timer(screens)?, "del timer"));
    }
    Ok(forbidden)
}

/// The name of the forbidden screen that an area touches.
pub fn touches_forbidden(area: Area, forbidden: &[(Display, &'static str)]) -> Option<&'static str> {
    forbidden.iter().find(|(screen, _)| area.touches(screen.area())).map(|(_, what)| *what)
}

/// The panel, only if it is away from the TVs and the timer: the menus that the app opens appear next
/// to it. `trial` is whether this build lets a computer have no timer.
pub async fn locate(
    windows: &dyn WindowManager,
    displays: &dyn Displays,
    config: &Config,
    trial: bool,
) -> Result<WindowRef> {
    let role = WindowRole::ZoomParticipants;
    let pattern = config.windows.pattern(role);
    if pattern.is_empty() {
        return Err(other(format!("Falta indicar en Configuración: {}.", role.label())));
    }
    let panel = windows.find(&pattern).await?.ok_or_else(|| {
        other("No se encontró el panel de participantes de Zoom. Ábrelo, sepáralo con «Separar» y déjalo donde no toque las teles ni el timer.")
    })?;
    let area = windows.placement(&panel).await?.area;
    let forbidden = forbidden_screens(&displays.list().await?, config, trial)?;
    if let Some(what) = touches_forbidden(area, &forbidden) {
        return Err(other(format!(
            "El panel de participantes de Zoom toca la pantalla {what}, y ahí la app no lo usa. Muévelo a otra pantalla o aléjalo de ese borde."
        )));
    }
    Ok(panel)
}

/// Someone the app may act on: Zoom left no doubt about who it is or about the camera.
pub fn usable(person: Participant) -> Result<Participant> {
    match &person.doubt {
        Some(doubt) => Err(other(format!("La app no puede usar a {} en Zoom. {doubt}", person.name))),
        None => Ok(person),
    }
}

/// The person to act on, in a list just read.
pub fn person_to_act_on(list: ParticipantList, id: &str) -> Result<Participant> {
    let complete = list.complete();
    let mut found = list.people.into_iter().filter(|person| person.id == id);
    match (found.next(), found.next()) {
        (Some(person), None) => usable(person),
        (Some(person), Some(_)) => Err(other(format!(
            "La app no puede usar a {} en Zoom. Hay otro participante con el mismo nombre.",
            person.name
        ))),
        (None, _) if complete => Err(PlatformError::ParticipantNotFound(id.into())),
        (None, _) => Err(PlatformError::ParticipantOutOfSight(id.into())),
    }
}

/// Every participant in the panel, in its order. A header, someone in the waiting room or the button
/// for all the participants is not one: a participant is a row with its own menu button.
pub fn participants(panel: &Node, texts: &ZoomConfig) -> Result<Vec<Participant>> {
    let missing: Vec<&str> =
        texts.reading_texts().into_iter().filter(|(text, _)| text.is_empty()).map(|(_, label)| label).collect();
    if !missing.is_empty() {
        return Err(other(format!("Falta indicar en Configuración: {}.", missing.join(", "))));
    }
    let mut rows = Vec::new();
    collect_rows(panel, &mut rows);
    let mut people: Vec<Participant> = rows.into_iter().filter_map(|row| read_row(row, texts)).collect();
    doubt_repeated(&mut people);
    Ok(people)
}

const REPEATED: &str = "Hay otro participante con el mismo nombre, y Zoom no da cómo distinguirlos.";

/// Zoom gives no way of telling apart two people with the same name.
pub fn doubt_repeated(people: &mut [Participant]) {
    let names: Vec<String> = people.iter().map(|person| person.name.clone()).collect();
    for person in people {
        let known = person.doubt.as_ref().is_some_and(|doubt| doubt.contains(REPEATED));
        if !known && names.iter().filter(|name| **name == person.name).count() > 1 {
            add_doubt(person, REPEATED);
        }
    }
}

/// What the panel has, when nobody is recognized in it. Without names: it can be sent to somebody.
/// `path` says where MSAA found a menu button, if it did.
pub fn nobody_recognized(panel: &Node, path: &str) -> PlatformError {
    fn count(node: &Node, found: &mut [usize; 5]) {
        found[0] += 1;
        match node.kind {
            Kind::List => found[1] += 1,
            Kind::ListItem => found[2] += 1,
            Kind::Text => found[3] += 1,
            Kind::SplitButton => found[4] += 1,
            Kind::Button | Kind::MenuItem | Kind::Other => {}
        }
        node.children.iter().for_each(|child| count(child, found));
    }
    let mut found = [0; 5];
    count(panel, &mut found);
    let [elements, lists, rows, texts, menus] = found;
    let path = if path.is_empty() { String::new() } else { format!(", ruta {path}") };
    other(format!(
        "La app leyó el panel de participantes de Zoom, pero no reconoció a nadie ({elements} elementos, {lists} listas, {rows} filas, {texts} textos, {menus} botones de menú{path}). Revisa en Configuración los textos de Zoom, o prueba la otra forma de leer el panel."
    ))
}

/// The app does not act on someone it doubts, so the camera does not count either.
fn add_doubt(person: &mut Participant, doubt: &str) {
    person.doubt = Some(match person.doubt.take() {
        Some(before) => format!("{before} {doubt}"),
        None => doubt.into(),
    });
    person.video_on = false;
}

fn collect_rows<'a>(node: &'a Node, rows: &mut Vec<&'a Node>) {
    if node.kind == Kind::ListItem {
        rows.push(node);
    }
    for child in &node.children {
        collect_rows(child, rows);
    }
}

/// What is inside a row, in order, without the rows that could be inside it.
fn inside<'a>(node: &'a Node, found: &mut Vec<&'a Node>) {
    for child in &node.children {
        if child.kind != Kind::ListItem {
            found.push(child);
            inside(child, found);
        }
    }
}

fn same_text(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// "Más opciones para Ana López" gives "Ana López".
pub fn menu_owner<'a>(button: &'a str, prefix: &str) -> Option<&'a str> {
    let rest = button.trim().strip_prefix(prefix)?.strip_prefix(' ')?.trim();
    (!rest.is_empty()).then_some(rest)
}

/// "(Anfitrión, yo)" has the mark of this laptop.
fn has_mark(text: &str, mark: &str) -> bool {
    let text = text.trim().trim_start_matches('(').trim_end_matches(')');
    text.split(',').any(|word| same_text(word, mark))
}

/// ", (Anfitrión, yo), Vídeo activado" gives "Anfitrión, yo".
fn role(said: &str) -> Option<&str> {
    let rest = said.trim_start_matches([',', ' ']).strip_prefix('(')?;
    rest.split_once(')').map(|(role, _)| role)
}

fn read_row(row: &Node, texts: &ZoomConfig) -> Option<Participant> {
    let mut found = Vec::new();
    inside(row, &mut found);
    let prefix = texts.more_options.trim();
    let menus: Vec<&str> = found
        .iter()
        .filter(|node| node.kind == Kind::SplitButton)
        .filter_map(|node| menu_owner(&node.name, prefix))
        .collect();
    let shown: Vec<&str> = found
        .iter()
        .filter(|node| node.kind == Kind::Text)
        .map(|node| node.name.trim())
        .filter(|text| !text.is_empty())
        .collect();

    let mut doubts = Vec::new();
    // MSAA may show other texts before the name, like the initials of the picture.
    let place = menus.first().and_then(|menu| shown.iter().rposition(|text| text == menu));
    let name = match (menus.as_slice(), shown.first()) {
        ([], _) => return None,
        ([menu], _) if place.is_some() => *menu,
        ([menu], first) => {
            doubts.push(format!("Zoom muestra «{}», pero su menú dice «{menu}».", first.unwrap_or(&"")));
            *menu
        }
        ([menu, ..], first) => {
            doubts.push("Su fila tiene más de un menú de participante.".to_string());
            first.unwrap_or(menu)
        }
    };
    // What the row says in its own name, after the name of the person.
    let said = row.name.trim().strip_prefix(name).unwrap_or(&row.name);
    // MSAA may also give a mark that Zoom does not show in this row, so its own name must say it too.
    let marker = texts.me_marker.trim();
    let me = shown.iter().skip(place.unwrap_or(0) + 1).any(|text| has_mark(text, marker))
        && role(said).is_some_and(|role| has_mark(role, marker));

    // Only an open camera has a button to stop it.
    let says = |text: &str| said.split(',').any(|part| same_text(part, text));
    let (on, off) = (says(&texts.video_on), says(&texts.video_off));
    let button = found.iter().any(|node| node.kind == Kind::Button && same_text(&node.name, &texts.stop_video));
    let (video_on, camera_doubt) = match (on, off, button) {
        (true, false, true) => (true, None),
        (false, true, false) => (false, None),
        (true, false, false) => (
            false,
            Some(format!(
                "Su fila dice «{}», pero no tiene el botón «{}».",
                texts.video_on.trim(),
                texts.stop_video.trim()
            )),
        ),
        (false, true, true) => (
            false,
            Some(format!(
                "Su fila dice «{}», pero tiene el botón «{}».",
                texts.video_off.trim(),
                texts.stop_video.trim()
            )),
        ),
        _ => (false, Some("Su fila no dice si la cámara está encendida.".to_string())),
    };
    doubts.extend(camera_doubt);

    Some(Participant {
        id: name.into(),
        name: name.into(),
        me,
        video_on: video_on && doubts.is_empty(),
        doubt: (!doubts.is_empty()).then(|| doubts.join(" ")),
    })
}

#[cfg(test)]
#[path = "zoom_panel_tests.rs"]
pub(crate) mod tests;
