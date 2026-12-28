//! "Copiar informe": what whoever maintains the app needs to know, to read it and send it by hand. It
//! leaves this computer, so it has no names of people. It never has the password of OBS.

use chrono::{DateTime, Local};

use super::known_people::lock;
use super::*;
use crate::checks::{CheckStatus, Light};
use crate::platform::Source;

/// When "Revisar sistema" ended, or was stopped, and what it found.
pub(super) type LastCheck = (DateTime<Local>, SystemCheck);

impl Engine {
    pub fn report(&self) -> String {
        let sources = self.platform.sources;
        let folder = self.log_file.folder().display().to_string();
        let text = {
            let inner = self.inner();
            let sections = [
                ("ESTADO", inner.describe_state()),
                ("INDICADORES", describe_lights(&inner.health, sources)),
                ("AVISOS ACTIVOS", inner.describe_notices()),
                ("ÚLTIMA REVISIÓN DEL SISTEMA", describe_check(inner.last_check.as_ref())),
                ("LO QUE HA HECHO LA APP", inner.describe_log()),
                ("CARPETA DEL REGISTRO", vec![folder]),
            ];
            let mut text = format!(
                "Informe de Control AV\nApp: {}\nFecha: {}\n",
                record::about(&self.platform),
                Local::now().format("%Y-%m-%d %H:%M:%S")
            );
            for (title, lines) in sections {
                text.push_str(&format!("\n{title}\n{}\n", lines.join("\n")));
            }
            text
        };
        lock(&self.people).hide(&hide_home(&text, &homes()))
    }
}

impl Inner {
    fn describe_state(&self) -> Vec<String> {
        let mut lines = match &self.state {
            AppState::Error { step, message, remaining, target } => vec![
                format!("Hay un paso sin terminar, para llegar a «{}»", title(*target)),
                format!("Falló: {step}. {message}"),
                format!("Falta: {}", remaining.join("; ")),
            ],
            AppState::Interrupted { session: Some(session) } => {
                vec![format!("La app se cerró sin terminar: «{}», desde {}", title(session.during), session.since)]
            }
            AppState::Interrupted { session: None } => {
                vec!["La app se cerró sin terminar, y no se pudo leer qué hacía".into()]
            }
            AppState::Idle => vec![title(Mode::Idle).into()],
            AppState::SpeakerOnTv => vec![title(Mode::SpeakerOnTv).into()],
            AppState::ImageShown => vec![title(Mode::ImageShown).into()],
            AppState::AssignmentPreparing => vec![title(Mode::AssignmentPreparing).into()],
            AppState::AssignmentLive => vec![title(Mode::AssignmentLive).into()],
            AppState::ZoomEnded => vec![title(Mode::ZoomEnded).into()],
        };
        if let Some(step) = &self.running {
            lines.push(format!("En curso: {} (paso {} de {})", step.label, step.number, step.total));
        }
        lines
    }

    fn describe_notices(&self) -> Vec<String> {
        let about = |what: &str, problem: &Option<String>| problem.as_ref().map(|problem| format!("{what}{problem}"));
        let notices = [
            about("", &self.warnings.text()),
            about("", &self.automatic_problem()),
            about("Título de la segunda ventana de Zoom: ", &self.zoom_title_problem),
            about("Título de la ventana multimedia de JW Library: ", &self.jw_title_problem),
            self.tv_problem.as_ref().map(|problem| problem.text.clone()),
            about("Personas de la asignación: ", &self.people_problem),
            about("", &self.session_problem),
            about("Por hacer en Zoom: ", &self.zoom_task),
            self.update_offer().map(|update| format!("Hay una actualización a la versión {}", update.version)),
        ];
        let notices: Vec<String> = notices.into_iter().flatten().map(|notice| format!("- {notice}")).collect();
        if notices.is_empty() {
            vec!["Ninguno".into()]
        } else {
            notices
        }
    }

    /// Oldest first, as it is read.
    fn describe_log(&self) -> Vec<String> {
        let mut lines = vec![];
        if self.log.len() >= LOG_KEPT {
            lines.push(format!("(Solo las últimas {LOG_KEPT} líneas. Lo anterior está en el registro)"));
        }
        lines.extend(self.log.iter().rev().map(|entry| {
            let mark = match entry.level {
                LogLevel::Info => "",
                LogLevel::Ok => "[listo] ",
                LogLevel::Error => "[error] ",
            };
            format!("{} {mark}{}", entry.time, entry.text)
        }));
        if lines.is_empty() {
            lines.push("Todavía nada".into());
        }
        lines
    }
}

fn title(mode: Mode) -> &'static str {
    match mode {
        Mode::Idle => "Todo normal",
        Mode::SpeakerOnTv => "Mostrando discursante",
        Mode::ImageShown => "Mostrando imagen",
        Mode::AssignmentPreparing => "Preparando asignación",
        Mode::AssignmentLive => "Asignación en curso",
        Mode::ZoomEnded => "Zoom terminado",
    }
}

fn note(source: Source) -> &'static str {
    match source {
        Source::Simulated => " (simulado)",
        Source::Real | Source::ByHand => "",
    }
}

fn describe_lights(health: &Health, sources: Sources) -> Vec<String> {
    let parts = [sources.obs, sources.zoom, sources.windows, sources.displays];
    let describe = |((name, light), source): ((&str, &Light), Source)| {
        let how = match light {
            Light::Ok => "listo".into(),
            Light::Problem { reason } => format!("con problema. {reason}"),
            Light::ByHand => "a mano".to_string(),
        };
        format!("{name}{}: {how}", note(source))
    };
    health.lights().into_iter().zip(parts).map(describe).collect()
}

fn describe_check(last: Option<&LastCheck>) -> Vec<String> {
    let Some((when, check)) = last else {
        return vec!["No se ha hecho desde que se abrió la app".into()];
    };
    let halfway =
        if check.stage == CheckStage::Done { "" } else { ". Se detuvo a la mitad porque empezó una acción" };
    let mut lines = vec![format!("{}{halfway}", when.format("%Y-%m-%d %H:%M:%S"))];
    lines.extend(check.items.iter().map(|item| {
        let mark = match item.status {
            CheckStatus::Ok => "[listo]",
            CheckStatus::Problem => "[problema]",
            CheckStatus::ByHand => "[a mano]",
        };
        format!("{mark} {}{}: {}", item.label, note(item.source), item.detail)
    }));
    lines
}

/// The folder of the user has their name.
fn homes() -> Vec<(String, &'static str)> {
    [("USERPROFILE", "%USERPROFILE%"), ("HOME", "~")]
        .into_iter()
        .filter_map(|(variable, shown)| Some((std::env::var(variable).ok()?, shown)))
        .collect()
}

fn hide_home(text: &str, homes: &[(String, &str)]) -> String {
    // Something like "/" would be everywhere.
    let homes = homes.iter().filter(|(home, _)| home.len() > 3);
    homes.fold(text.to_string(), |text, (home, shown)| text.replace(home.as_str(), shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_of_the_user_is_not_in_the_report() {
        let homes = [("C:\\Users\\Rosa".to_string(), "%USERPROFILE%"), ("/".to_string(), "~")];
        assert_eq!(
            hide_home("C:\\Users\\Rosa\\AppData\\logs y https://", &homes),
            "%USERPROFILE%\\AppData\\logs y https://"
        );
    }
}
