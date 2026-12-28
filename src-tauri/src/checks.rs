//! "Revisar sistema": what has to be ready before the meeting.

use std::future::Future;
use std::time::Duration;

use tokio::time::timeout;

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::config::{Config, TvSource, WindowPattern, WindowRole, ZoomWindow};
use crate::machine::jw_windows::{media_window, JW_MEDIA_MISSING};
use crate::machine::sequences::{own_participant, within, Context};
use crate::machine::zoom_windows::second_window;
use crate::platform::timer_guard::{same_program, TimerGuard};
use crate::platform::{
    CaptureTarget, Display, Platform, PlatformError, Result, Source, WindowRef, ZoomController, ZoomUse,
};

const LIMIT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CheckStatus {
    Ok,
    Problem,
    /// The app cannot check it. The volunteer has to look.
    ByHand,
}

/// Something the volunteer can solve from the check itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CheckFix {
    OpenProjector,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct CheckItem {
    pub label: String,
    /// A green light on something simulated says nothing about the real equipment.
    pub source: Source,
    pub status: CheckStatus,
    /// What was found, or what to do about it.
    pub detail: String,
    pub fix: Option<CheckFix>,
}

/// How far "Revisar sistema" is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum CheckStage {
    Checking {
        /// What is being looked at.
        label: String,
    },
    Done,
    /// An action started, so the rest was not looked at.
    Stopped,
}

/// All that is known so far, so the results of two checks never mix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct SystemCheck {
    pub items: Vec<CheckItem>,
    pub stage: CheckStage,
}

/// One light in the top bar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Light {
    Ok,
    Problem {
        reason: String,
    },
    /// The app cannot know. The volunteer has to look.
    ByHand,
}

impl Light {
    pub fn is_ok(&self) -> bool {
        *self == Self::Ok
    }
}

impl Default for Light {
    fn default() -> Self {
        Self::Problem { reason: "Todavía no se ha revisado.".into() }
    }
}

impl<T> From<Result<T>> for Light {
    fn from(result: Result<T>) -> Self {
        match result {
            Ok(_) => Self::Ok,
            Err(error) => Self::Problem { reason: error.to_string() },
        }
    }
}

/// Lights in the top bar.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, Type)]
pub struct Health {
    pub obs: Light,
    pub zoom: Light,
    pub jw: Light,
    pub displays: Light,
}

impl Health {
    pub fn lights(&self) -> [(&'static str, &Light); 4] {
        [("OBS", &self.obs), ("Zoom", &self.zoom), ("JW Library", &self.jw), ("Pantallas", &self.displays)]
    }
}

pub async fn health(platform: &Platform, config: &Config) -> Health {
    // Only the one for the TVs counts, not the main one.
    let jw = async {
        let media = media_window(platform, config).await?;
        media.ok_or_else(|| PlatformError::Other(JW_MEDIA_MISSING.into()))
    };
    let zoom = async {
        match &platform.zoom {
            Some(zoom) => within(LIMIT, check_meeting(zoom.as_ref(), config)).await.into(),
            None => Light::ByHand,
        }
    };
    let (obs, zoom, jw, displays) = tokio::join!(
        within(LIMIT, platform.obs.current_scene()),
        zoom,
        within(LIMIT, jw),
        within(LIMIT, check_displays(platform, config)),
    );
    Health { obs: obs.into(), zoom, jw: jw.into(), displays: displays.into() }
}

async fn check_displays(platform: &Platform, config: &Config) -> Result<String> {
    let displays = platform.displays.list().await?;
    let expected = config.displays.expected_count as usize;
    if displays.len() != expected {
        return Err(PlatformError::Other(format!(
            "Hay {} y deberían ser {expected}. Revisa los cables y el extensor HDMI.",
            displays.len()
        )));
    }
    config.displays.find_tv(&displays)?;
    Ok(format!("{expected} conectadas"))
}

fn other<T>(message: impl Into<String>) -> Result<T> {
    Err(PlatformError::Other(message.into()))
}

async fn check_scenes(platform: &Platform, config: &Config) -> Result<String> {
    let scenes = platform.obs.scenes().await?;
    let obs = &config.obs;
    for wanted in [&obs.projector_scene, &obs.image_scene, &obs.webcam_scene] {
        if wanted.trim().is_empty() {
            return Err(PlatformError::Other("Falta elegir las escenas en Configuración.".into()));
        }
        if !scenes.contains(wanted) {
            return Err(PlatformError::SceneNotFound(wanted.clone()));
        }
    }
    Ok("Encontradas".into())
}

/// The sources that the app shows and hides, chosen and each one once in the scene.
async fn check_projector_sources(platform: &Platform, config: &Config) -> Result<String> {
    let scene = config.obs.projector_scene.trim();
    let wanted: Vec<&str> = TvSource::ALL.iter().map(|source| config.obs.sources.get(*source)).collect();
    // The one of the assignment is only needed where the app can do assignments.
    let needed = if platform.zoom_use() == ZoomUse::Controls { &wanted[..] } else { &wanted[..2] };
    if scene.is_empty() || needed.iter().any(|name| name.is_empty()) {
        return other("Falta elegir en Configuración la escena del proyector y sus fuentes.");
    }
    let sources = platform.obs.sources(scene).await?;
    for name in wanted.iter().filter(|name| !name.is_empty()) {
        match sources.iter().filter(|source| source == name).count() {
            1 => {}
            0 => return Err(PlatformError::SourceNotFound { scene: scene.into(), name: (*name).into() }),
            _ => {
                return other(format!("La fuente «{name}» está más de una vez en la escena «{scene}». Deja solo una."))
            }
        }
    }
    Ok(format!("En la escena «{scene}»"))
}

/// Open on the TVs, and only there. If it is missing, the check offers to open it.
async fn check_projector(platform: &Platform, config: &Config) -> (Result<String>, Option<CheckFix>) {
    let context = Context::new(platform.clone(), config.clone(), vec![]);
    let found = match context.projectors().await {
        Ok((_, found)) => found,
        Err(error) => return (Err(error), None),
    };
    let scene = config.obs.projector_scene.trim();
    let elsewhere = || {
        format!(
            "Hay un proyector de OBS en {}. Ciérralo con Esc: podría tapar otra pantalla.",
            found.elsewhere.join(" y ")
        )
    };
    match found.on_tv.as_slice() {
        [] if found.elsewhere.is_empty() => (other("No está abierto en las teles."), Some(CheckFix::OpenProjector)),
        [] => (other(format!("{} No hay ninguno en las teles.", elsewhere())), None),
        [_] if !found.elsewhere.is_empty() => (other(elsewhere()), None),
        // OBS puts the name of the scene in the title.
        [window] if !scene.is_empty() && !window.title.contains(scene) => (
            other(format!(
                "En las teles hay un proyector «{}», que no es el de la escena «{scene}». Ciérralo con Esc y ábrelo otra vez.",
                window.title
            )),
            None,
        ),
        [_] => (Ok("Abierto en las teles".into()), None),
        several => (other(format!("Hay {} proyectores en las teles. Deja solo uno: cierra los demás con Esc.", several.len())), None),
    }
}

/// Each Zoom capture looks for its exact title, so OBS never takes one window for the other.
async fn check_zoom_captures(platform: &Platform, config: &Config) -> Result<String> {
    let sources = &config.obs.sources;
    let second = config.windows.zoom_second_title.trim();
    let (speaker, assignment) = (sources.get(TvSource::Speaker), sources.get(TvSource::Assignment));
    if speaker.is_empty() || second.is_empty() {
        return other(
            "Falta elegir en Configuración la fuente del discursante y el título de la segunda ventana de Zoom.",
        );
    }
    let mut wanted = vec![(speaker, second.to_string())];
    if !assignment.is_empty() && assignment != speaker {
        let title = match config.zoom.assignment_window {
            ZoomWindow::Second => second.to_string(),
            ZoomWindow::Main => {
                let pattern = config.windows.pattern(WindowRole::ZoomMain);
                let main = if pattern.is_empty() { None } else { platform.windows.find(&pattern).await? };
                match main {
                    Some(main) => main.title,
                    None => {
                        return other(format!(
                            "No se puede revisar «{assignment}»: no se encontró la ventana principal de Zoom."
                        ));
                    }
                }
            }
        };
        wanted.push((assignment, title));
    }
    let mut found = vec![];
    for (source, title) in wanted {
        found.push(check_capture(source, platform.obs.window_capture(source).await?, &title)?);
    }
    Ok(found.join(", "))
}

/// A window capture that looks for exactly this title.
fn check_capture(source: &str, target: Option<CaptureTarget>, title: &str) -> Result<String> {
    match target {
        None => other(format!("La fuente «{source}» no es una captura de ventana.")),
        Some(target) if !target.by_title => other(format!(
            "En la fuente «{source}» de OBS, elige «El título debe coincidir» en «Coincidencia de ventana»."
        )),
        // OBS does not mind uppercase.
        Some(target) if target.title.to_lowercase() != title.to_lowercase() => other(format!(
            "La fuente «{source}» busca la ventana «{}» y debe buscar «{title}». Elígela otra vez en OBS.",
            target.title
        )),
        Some(_) => Ok(format!("«{source}» busca «{title}»")),
    }
}

/// The captures of JW Library look for the title of the one on the TVs, also in the scene that goes to
/// Zoom with the image. With the old title they would show the main window.
async fn check_jw_captures(platform: &Platform, config: &Config) -> Result<String> {
    let windows = &config.windows;
    let (source, title) = (config.obs.sources.get(TvSource::JwLibrary), windows.jw_media_title.trim());
    let scene = config.obs.image_scene.trim();
    if source.is_empty() || title.is_empty() || scene.is_empty() || !windows.knows_jw_library() {
        return other(
            "Falta elegir en Configuración la fuente de JW Library, la escena con la imagen, o la ventana multimedia y su título.",
        );
    }
    let mut found = vec![check_capture(source, platform.obs.window_capture(source).await?, title)?];
    let mut in_image_scene = false;
    for (name, target) in platform.obs.window_captures(scene).await? {
        if name == source {
            in_image_scene = true;
        } else if same_program(&target.program, &windows.jw_media.process) {
            in_image_scene = true;
            found.push(check_capture(&name, Some(target), title)?);
        }
    }
    // It may be inside a group or another scene, where the app does not look.
    if !in_image_scene {
        found.push(format!("en la escena «{scene}» no se ve ninguna captura de JW Library: revísala en OBS"));
    }
    Ok(found.join(", "))
}

/// `closed` is what to say when it is not there.
async fn open_window(platform: &Platform, pattern: &WindowPattern, closed: &str) -> Result<WindowRef> {
    if pattern.is_empty() {
        return Err(PlatformError::Other("Falta indicar esta ventana en Configuración.".into()));
    }
    platform.windows.find(pattern).await?.ok_or_else(|| PlatformError::Other(closed.into()))
}

async fn check_window(
    platform: &Platform,
    pattern: &WindowPattern,
    find: impl Fn(&[Display]) -> Result<Display>,
    place: &str,
    closed: &str,
) -> Result<String> {
    let window = open_window(platform, pattern, closed).await?;
    let display = find(&platform.displays.list().await?)?.index;
    if platform.windows.placement(&window).await?.display != display {
        return Err(PlatformError::Other(format!("Está abierta, pero debe estar en {place} (pantalla {display}).")));
    }
    Ok(format!("En {place}"))
}

/// The one for the TVs, with the title that OBS looks for.
async fn check_jw_window(platform: &Platform, config: &Config) -> Result<String> {
    let title = config.windows.jw_media_title.trim();
    if title.is_empty() {
        return other("Falta indicar en Configuración el título para la ventana multimedia de JW Library.");
    }
    match media_window(platform, config).await? {
        None => other(JW_MEDIA_MISSING),
        Some(media) if media.has_title(title) => Ok(format!("En las teles, con el título «{title}»")),
        Some(media) => other(format!(
            "Se llama «{}» y debe llamarse «{title}», para que OBS la distinga. La app se lo pone sola; si no lo logra, el registro dice por qué.",
            media.title_without(title)
        )),
    }
}

async fn check_main_zoom_window(platform: &Platform, config: &Config) -> Result<String> {
    let closed = "No está abierta, o la app no reconoce su barra de herramientas.";
    let window = open_window(platform, &config.windows.pattern(WindowRole::ZoomMain), closed).await?;
    // Minimized, OBS cannot capture it.
    let display = platform.windows.placement(&window).await?.display;
    Ok(format!("Abierta, en la pantalla {display}"))
}

/// On the TVs, and with the title that OBS looks for.
async fn check_second_zoom_window(platform: &Platform, config: &Config) -> Result<String> {
    let pattern = config.windows.pattern(WindowRole::ZoomSecond);
    let closed = "No está abierta. En Zoom, activa «Usar monitores duales».";
    // Any doubt about which one it is goes before where it is.
    let second = if pattern.is_empty() { None } else { second_window(platform, config).await? };
    let place = check_window(platform, &pattern, |all| config.displays.find_tv(all), "las teles", closed).await?;
    let title = config.windows.zoom_second_title.trim();
    match second {
        Some(window) if window.title == title => Ok(format!("{place}, con el título «{title}»")),
        Some(window) => Err(PlatformError::Other(format!(
            "Se llama «{}» y debe llamarse «{title}», para que OBS la distinga. La app se lo pone sola; si no lo logra, el registro dice por qué.",
            window.title
        ))),
        None => Err(PlatformError::Other(
            "No se sabe si es la segunda, porque no se encontró la ventana principal.".into(),
        )),
    }
}

/// Whether the app knows what it must never touch. Without this it moves no window.
async fn check_timer(platform: &Platform, config: &Config) -> Result<String> {
    let guard = TimerGuard::new(config, platform.trial)?;
    let displays = platform.displays.list().await?;
    let (Some(screen), Some(program)) = (guard.screen(&displays)?, guard.program()) else {
        return Ok("Este equipo no tiene timer".into());
    };
    if !platform.windows.list().await?.iter().any(|window| same_program(&window.pattern.process, program)) {
        return Err(PlatformError::Other(format!(
            "Su pantalla está protegida, pero su programa ({program}) no se ve abierto. Si ya está abierto, elígelo otra vez en Configuración."
        )));
    }
    Ok(format!("La app no lo toca: pantalla {} y programa {program}", screen.index))
}

fn item(label: &str, source: Source, result: Result<String>) -> CheckItem {
    let (status, detail) = match result {
        Ok(detail) => (CheckStatus::Ok, detail),
        Err(error) => (CheckStatus::Problem, error.to_string()),
    };
    CheckItem { label: label.into(), source, status, detail, fix: None }
}

fn by_hand(label: &str, detail: &str) -> CheckItem {
    CheckItem {
        label: label.into(),
        source: Source::ByHand,
        status: CheckStatus::ByHand,
        detail: detail.into(),
        fix: None,
    }
}

async fn check_meeting(zoom: &dyn ZoomController, config: &Config) -> Result<String> {
    if zoom.in_meeting(config).await? {
        Ok("En una reunión".into())
    } else {
        Err(PlatformError::NotInMeeting)
    }
}

async fn check_camera(platform: &Platform, config: &Config) -> Result<String> {
    let own = own_participant(platform, config).await?;
    if let Some(doubt) = own.doubt {
        return other(format!("Zoom no deja claro cómo está. {doubt}"));
    }
    if own.video_on {
        Ok("Encendida".into())
    } else {
        Err(PlatformError::CameraOff(own.name))
    }
}

/// Opens and closes the menu of our own row without choosing anything. It shows before the meeting
/// that the app can use the menus, and with which texts.
async fn check_menu(platform: &Platform, config: &Config) -> Result<String> {
    let own = own_participant(platform, config).await?;
    let Some(zoom) = &platform.zoom else { return other("La app no controla Zoom.") };
    let spotlighted = zoom.spotlighted(config, &own.id).await?;
    Ok(format!(
        "Se abre y se cierra. Nuestra cámara {}",
        if spotlighted { "está destacada" } else { "no está destacada" }
    ))
}

/// On the monitor of the AV equipment, and the app understands what it says.
async fn check_panel(platform: &Platform, config: &Config) -> Result<String> {
    let place = check_window(
        platform,
        &config.windows.pattern(WindowRole::ZoomParticipants),
        |all| config.displays.find_operator(all),
        "el monitor del equipo AV",
        "No está abierto. En Zoom, abre «Participantes» y sepáralo con «Separar».",
    )
    .await?;
    let Some(zoom) = &platform.zoom else { return Ok(place) };
    let list = zoom.participants(config).await?;
    let people = &list.people;
    if people.is_empty() {
        return other(format!(
            "{place}, pero la app no reconoce a ningún participante. Revisa en Configuración el texto «{}».",
            config.zoom.more_options.trim()
        ));
    }
    let doubts = people.iter().filter(|person| person.doubt.is_some()).count();
    let read = match (people.len(), list.total) {
        (count, Some(total)) if count < total => format!("{count} de {total} participantes, los que están a la vista"),
        (1, _) => "1 participante".to_string(),
        (count, _) => format!("{count} participantes"),
    };
    match doubts {
        0 => Ok(format!("{place}. Lee {read}")),
        1 => Ok(format!("{place}. Lee {read}, 1 con dudas (míralo en «Probar Zoom»)")),
        _ => Ok(format!("{place}. Lee {read}, {doubts} con dudas (míralos en «Probar Zoom»)")),
    }
}

async fn check_virtual_camera(platform: &Platform) -> Result<String> {
    if platform.obs.virtual_camera().await? {
        Ok("Encendida".into())
    } else {
        other("Está apagada: a Zoom no le llega la imagen. En OBS, pulsa “Iniciar cámara virtual”.")
    }
}

/// Fills in one result after the other, and tells about each one.
pub struct Progress<'a> {
    pub check: SystemCheck,
    report: &'a (dyn Fn(&SystemCheck) + Send + Sync),
}

impl<'a> Progress<'a> {
    /// `first` is what is looked at before the results.
    pub fn new(first: &str, report: &'a (dyn Fn(&SystemCheck) + Send + Sync)) -> Self {
        let check = SystemCheck { items: vec![], stage: CheckStage::Checking { label: first.into() } };
        report(&check);
        Self { check, report }
    }

    pub fn enter(&mut self, stage: CheckStage) {
        self.check.stage = stage;
        (self.report)(&self.check);
    }

    async fn look(&mut self, label: &str, source: Source, limit: Duration, work: impl Future<Output = Result<String>>) {
        self.enter(CheckStage::Checking { label: label.into() });
        let result = within(limit, work).await;
        self.check.items.push(item(label, source, result));
    }
}

/// Dropping it leaves in `progress` what was already looked at.
pub async fn check_system(platform: &Platform, config: &Config, progress: &mut Progress<'_>) {
    let sources = platform.sources;
    let missing = config.missing(platform.zoom_use());
    let settings = if missing.is_empty() {
        Ok("Completa".into())
    } else {
        Err(PlatformError::Other(format!("Falta: {}.", missing.join(", "))))
    };
    let obs = async {
        platform.obs.connect(&config.obs).await?;
        Ok("Conectado".into())
    };

    // One at a time: reading the scenes needs the OBS connection made just before.
    progress.check.items.push(item("Configuración", Source::Real, settings));
    progress.look("Pantallas", sources.displays, LIMIT, check_displays(platform, config)).await;
    progress.look("Timer", sources.windows, LIMIT, check_timer(platform, config)).await;
    progress.look("OBS", sources.obs, LIMIT, obs).await;
    progress.look("Escenas de OBS", sources.obs, LIMIT, check_scenes(platform, config)).await;
    progress.look("Cámara virtual de OBS", sources.obs, LIMIT, check_virtual_camera(platform)).await;
    progress.look("Fuentes del proyector", sources.obs, LIMIT, check_projector_sources(platform, config)).await;

    let label = "Proyector de OBS";
    progress.enter(CheckStage::Checking { label: label.into() });
    let (projector, fix) =
        timeout(LIMIT, check_projector(platform, config)).await.unwrap_or_else(|_| (other("No hubo respuesta."), None));
    progress.check.items.push(CheckItem { fix, ..item(label, sources.windows, projector) });

    if let Some(zoom) = &platform.zoom {
        let reading = platform.zoom_reading();
        // Our own row may be out of sight in the panel.
        let search = LIMIT + config.timing.search();
        progress.look("Reunión de Zoom", reading, LIMIT, check_meeting(zoom.as_ref(), config)).await;
        progress.look("Panel de participantes", reading, LIMIT, check_panel(platform, config)).await;
        progress.look("Nuestra cámara en Zoom", reading, search, check_camera(platform, config)).await;
        // Only where the app spotlights: it is the only check that opens something in Zoom.
        if platform.zoom_use() == ZoomUse::Controls {
            progress.look("Menú de Zoom", reading, search, check_menu(platform, config)).await;
        }
    } else {
        progress.check.items.extend([
            by_hand("Reunión de Zoom", "Mira en Zoom que la reunión esté abierta."),
            by_hand("Nuestra cámara en Zoom", "Mira en Zoom que esté encendida."),
        ]);
    }

    let windows = sources.windows;
    progress.look("Ventana principal de Zoom", windows, LIMIT, check_main_zoom_window(platform, config)).await;
    progress.look("Segunda ventana de Zoom", windows, LIMIT, check_second_zoom_window(platform, config)).await;
    progress.look("Ventana multimedia de JW Library", windows, LIMIT, check_jw_window(platform, config)).await;
    progress.look("Capturas de Zoom en OBS", sources.obs, LIMIT, check_zoom_captures(platform, config)).await;
    progress.look("Capturas de JW Library en OBS", sources.obs, LIMIT, check_jw_captures(platform, config)).await;
}
