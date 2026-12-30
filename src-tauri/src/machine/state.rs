//! States, the buttons that move between them, and nothing else.

use serde::{Deserialize, Serialize};
use specta::Type;

use crate::session::Session;

/// States where nothing is wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Mode {
    Idle,
    SpeakerOnTv,
    ImageShown,
    AssignmentPreparing,
    AssignmentLive,
    /// "Terminar con Zoom": no projector, and JW Library on the TVs for the rest of the meeting.
    ZoomEnded,
}

impl Mode {
    /// Nothing is going on, so there is nothing to remember if the app closes.
    pub fn is_normal(self) -> bool {
        matches!(self, Self::Idle | Self::ZoomEnded)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AppState {
    Idle,
    SpeakerOnTv,
    ImageShown,
    AssignmentPreparing,
    AssignmentLive,
    ZoomEnded,
    Error {
        step: String,
        message: String,
        /// The failed step and the ones after it, to finish by hand.
        remaining: Vec<String>,
        /// Where "Intentar este paso otra vez" and "Ya lo terminé a mano" lead.
        target: Mode,
    },
    /// The app was closed with something going on. It touches nothing until a button is pressed.
    Interrupted {
        /// `None` when the file could not be read, so nobody knows who was spotlighted.
        session: Option<Session>,
    },
}

impl From<Mode> for AppState {
    fn from(mode: Mode) -> Self {
        match mode {
            Mode::Idle => Self::Idle,
            Mode::SpeakerOnTv => Self::SpeakerOnTv,
            Mode::ImageShown => Self::ImageShown,
            Mode::AssignmentPreparing => Self::AssignmentPreparing,
            Mode::AssignmentLive => Self::AssignmentLive,
            Mode::ZoomEnded => Self::ZoomEnded,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    PutSpeaker,
    EndSpeech,
    ShowImage,
    HideImage,
    PrepareAssignment,
    CancelAssignment,
    StartAssignment,
    EndAssignment,
    Restore,
    /// "Terminar con Zoom".
    EndZoom,
    /// "Intentar este paso otra vez": the step that failed and the ones after it.
    Retry,
    /// "Ya lo terminé a mano".
    ConfirmManual,
    /// "Ya está todo normal", after the app was closed with something going on.
    ConfirmNormal,
}

impl Action {
    pub const ALL: [Action; 13] = [
        Action::PutSpeaker,
        Action::EndSpeech,
        Action::ShowImage,
        Action::HideImage,
        Action::PrepareAssignment,
        Action::CancelAssignment,
        Action::StartAssignment,
        Action::EndAssignment,
        Action::Restore,
        Action::EndZoom,
        Action::Retry,
        Action::ConfirmManual,
        Action::ConfirmNormal,
    ];

    /// Text for the action log.
    pub fn label(self) -> &'static str {
        match self {
            Action::PutSpeaker => "Poner discursante en las teles",
            Action::EndSpeech => "Terminar discurso",
            Action::ShowImage => "Mostrar imagen",
            Action::HideImage => "Quitar imagen",
            Action::PrepareAssignment => "Preparar asignación",
            Action::CancelAssignment => "Cancelar asignación",
            Action::StartAssignment => "Iniciar asignación",
            Action::EndAssignment => "Terminar asignación",
            Action::Restore => "Restaurar",
            Action::EndZoom => "Terminar con Zoom",
            Action::Retry => "Intentar este paso otra vez",
            Action::ConfirmManual => "Ya lo terminé a mano",
            Action::ConfirmNormal => "Ya está todo normal",
        }
    }
}

impl AppState {
    /// Where an action leads from this state, or `None` if it does not apply.
    pub fn next(&self, action: Action) -> Option<Mode> {
        match (self, action) {
            // Restoring would open the projector again. Ending again closes it if somebody opened it.
            (Self::ZoomEnded, Action::Restore) => None,
            (_, Action::Restore) => Some(Mode::Idle),
            (_, Action::EndZoom) => Some(Mode::ZoomEnded),
            // Zoom may be needed again. The first step opens the projector.
            (Self::ZoomEnded, Action::PutSpeaker) => Some(Mode::SpeakerOnTv),
            (Self::ZoomEnded, Action::PrepareAssignment) => Some(Mode::AssignmentPreparing),
            (Self::Error { target, .. }, Action::Retry | Action::ConfirmManual) => Some(*target),
            (Self::Interrupted { .. }, Action::ConfirmNormal) => Some(Mode::Idle),
            (Self::Idle, Action::PutSpeaker) => Some(Mode::SpeakerOnTv),
            (Self::SpeakerOnTv, Action::ShowImage) => Some(Mode::ImageShown),
            (Self::ImageShown, Action::HideImage) => Some(Mode::SpeakerOnTv),
            (Self::SpeakerOnTv, Action::EndSpeech) => Some(Mode::Idle),
            (Self::Idle, Action::PrepareAssignment) => Some(Mode::AssignmentPreparing),
            (Self::AssignmentPreparing, Action::CancelAssignment) => Some(Mode::Idle),
            (Self::AssignmentPreparing, Action::StartAssignment) => Some(Mode::AssignmentLive),
            (Self::AssignmentLive, Action::EndAssignment) => Some(Mode::Idle),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_state_accepts_only_its_own_actions() {
        use Action::*;
        let error = AppState::Error {
            step: String::new(),
            message: String::new(),
            remaining: vec![],
            target: Mode::ImageShown,
        };
        let expected = [
            (AppState::Idle, vec![PutSpeaker, PrepareAssignment, Restore, EndZoom]),
            (AppState::SpeakerOnTv, vec![EndSpeech, ShowImage, Restore, EndZoom]),
            (AppState::ImageShown, vec![HideImage, Restore, EndZoom]),
            (AppState::AssignmentPreparing, vec![CancelAssignment, StartAssignment, Restore, EndZoom]),
            (AppState::AssignmentLive, vec![EndAssignment, Restore, EndZoom]),
            (AppState::ZoomEnded, vec![PutSpeaker, PrepareAssignment, EndZoom]),
            (error, vec![Restore, EndZoom, Retry, ConfirmManual]),
            (AppState::Interrupted { session: None }, vec![Restore, EndZoom, ConfirmNormal]),
        ];
        for (state, actions) in expected {
            let accepted: Vec<Action> =
                Action::ALL.into_iter().filter(|action| state.next(*action).is_some()).collect();
            assert_eq!(accepted, actions, "{state:?}");
        }
    }
}
