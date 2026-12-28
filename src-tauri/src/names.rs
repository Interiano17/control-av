//! Flexible comparison between the names typed by the volunteer and the ones shown in Zoom.

use serde::{Deserialize, Serialize};
use specta::Type;
use unicode_normalization::{char::is_combining_mark, UnicodeNormalization};

use crate::platform::Participant;

const PREFIXES: [&str; 6] = ["hno", "hna", "hnos", "hnas", "hermano", "hermana"];

/// Words of a name, without case, accents, "(iPhone)" style suffixes or "Hno." style prefixes.
pub fn words(name: &str) -> Vec<String> {
    let mut depth = 0u32;
    let mut plain = String::new();
    for letter in name.nfd().filter(|letter| !is_combining_mark(*letter)) {
        match letter {
            '(' | '[' => {
                depth += 1;
                plain.push(' ');
            }
            ')' | ']' => depth = depth.saturating_sub(1),
            _ if depth > 0 => {}
            _ if letter.is_alphanumeric() => plain.extend(letter.to_lowercase()),
            _ => plain.push(' '),
        }
    }
    plain.split_whitespace().skip_while(|word| PREFIXES.contains(word)).map(str::to_string).collect()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Candidate {
    pub id: String,
    pub name: String,
}

impl From<&Participant> for Candidate {
    fn from(participant: &Participant) -> Self {
        Self { id: participant.id.clone(), name: participant.name.clone() }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SlotStatus {
    /// The list of Zoom has not been read yet.
    Searching,
    NotFound,
    /// Not seen, and the whole list could not be seen either.
    OutOfSight,
    /// The volunteer has to choose. The app never guesses.
    Ambiguous {
        candidates: Vec<Candidate>,
    },
    /// The person chosen by the volunteer is not in the meeting. Nobody takes their place by themselves.
    ChosenGone {
        participant: Candidate,
        /// The ones there with a similar name, to choose again.
        candidates: Vec<Candidate>,
    },
    /// Both names point to the same person.
    SameAsOther {
        participant: Candidate,
    },
    CameraOff {
        participant: Candidate,
    },
    /// Zoom left a doubt about this person, so the app does not act on them.
    Doubt {
        participant: Candidate,
        reason: String,
    },
    Ready {
        participant: Candidate,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, Type)]
pub struct Slot {
    pub name: String,
    pub status: SlotStatus,
}

impl Slot {
    pub fn searching(name: &str) -> Self {
        Self { name: name.into(), status: SlotStatus::Searching }
    }

    pub fn ready(&self) -> Option<&Candidate> {
        match &self.status {
            SlotStatus::Ready { participant } => Some(participant),
            _ => None,
        }
    }

    /// Not in the list that was read.
    pub fn is_missing(&self) -> bool {
        matches!(self.status, SlotStatus::NotFound | SlotStatus::ChosenGone { .. })
    }
}

/// With an incomplete list, nobody can say that a person is not in the meeting.
pub fn doubt_absences(slots: &mut [Slot]) {
    for slot in slots.iter_mut().filter(|slot| slot.is_missing()) {
        slot.status = SlotStatus::OutOfSight;
    }
}

enum Match<'a> {
    None,
    One(&'a Participant),
    Many(Vec<&'a Participant>),
}

impl Match<'_> {
    fn candidates(self) -> Vec<Candidate> {
        match self {
            Match::None => vec![],
            Match::One(participant) => vec![participant.into()],
            Match::Many(list) => list.into_iter().map(Candidate::from).collect(),
        }
    }
}

fn find<'a>(typed: &str, participants: &[&'a Participant]) -> Match<'a> {
    let typed = words(typed);
    if typed.is_empty() {
        return Match::None;
    }
    let contains = |all: &[String], part: &[String]| part.iter().all(|word| all.contains(word));
    let mut full = Vec::new();
    let mut partial = Vec::new();
    for participant in participants {
        let shown = words(&participant.name);
        if contains(&shown, &typed) {
            full.push(*participant);
        } else if !shown.is_empty() && contains(&typed, &shown) {
            // Zoom shows less than what was typed, for example just "Ana".
            partial.push(*participant);
        }
    }
    match (full.as_slice(), partial.is_empty()) {
        ([], true) => Match::None,
        ([only], true) => Match::One(only),
        _ => Match::Many(full.into_iter().chain(partial).collect()),
    }
}

fn status_of(participant: &Participant) -> SlotStatus {
    if let Some(reason) = &participant.doubt {
        SlotStatus::Doubt { participant: participant.into(), reason: reason.clone() }
    } else if participant.video_on {
        SlotStatus::Ready { participant: participant.into() }
    } else {
        SlotStatus::CameraOff { participant: participant.into() }
    }
}

/// How the people already on the TVs are now, with their name in Zoom. Only them: somebody else with a
/// similar name does not take their place.
pub fn follow(live: &[Candidate], participants: &[Participant]) -> Vec<Slot> {
    let status = |person: &Candidate| {
        let found = participants.iter().find(|participant| participant.id == person.id);
        found.map_or(SlotStatus::NotFound, status_of)
    };
    live.iter().map(|person| Slot { name: person.name.clone(), status: status(person) }).collect()
}

/// Finds who each typed name is. `chosen` holds the people picked by the volunteer. This laptop is never
/// one of them.
pub fn resolve(names: &[String], chosen: &[Option<Candidate>], participants: &[Participant]) -> Vec<Slot> {
    let others: Vec<&Participant> = participants.iter().filter(|participant| !participant.me).collect();
    let mut taken: Vec<String> = Vec::new();
    names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let found = match chosen.get(index).and_then(Option::as_ref) {
                Some(person) => match others.iter().find(|participant| participant.id == person.id) {
                    Some(participant) => Match::One(participant),
                    None => {
                        let candidates = find(name, &others).candidates();
                        let status = SlotStatus::ChosenGone { participant: person.clone(), candidates };
                        return Slot { name: name.clone(), status };
                    }
                },
                None => find(name, &others),
            };
            let status = match found {
                Match::None => SlotStatus::NotFound,
                Match::Many(_) => SlotStatus::Ambiguous { candidates: found.candidates() },
                Match::One(participant) if taken.contains(&participant.id) => {
                    SlotStatus::SameAsOther { participant: participant.into() }
                }
                Match::One(participant) => {
                    taken.push(participant.id.clone());
                    status_of(participant)
                }
            };
            Slot { name: name.clone(), status }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn people(list: &[(&str, bool)]) -> Vec<Participant> {
        list.iter()
            .enumerate()
            .map(|(index, (name, video_on))| Participant {
                id: format!("p{index}"),
                name: name.to_string(),
                me: false,
                video_on: *video_on,
                doubt: None,
            })
            .collect()
    }

    fn status(typed: &str, list: &[(&str, bool)]) -> SlotStatus {
        resolve(&[typed.to_string()], &[None], &people(list)).remove(0).status
    }

    fn is_ready(status: SlotStatus, id: &str) -> bool {
        matches!(status, SlotStatus::Ready { participant } if participant.id == id)
    }

    #[test]
    fn ignores_case_accents_prefixes_and_devices() {
        for shown in ["ANA LOPEZ", "Hna. Ana López (iPhone)", "hermana ana lopez", "Ana  López (Android)", "López, Ana"]
        {
            assert!(is_ready(status("Ana López", &[(shown, true)]), "p0"), "{shown}");
            assert!(is_ready(status("Hna. ana lopez", &[(shown, true)]), "p0"), "{shown}");
        }
        // Accents typed as separate characters are the same name.
        assert!(is_ready(status("Jose\u{301} Nun\u{303}ez", &[("José Núñez", true)]), "p0"));
    }

    #[test]
    fn compares_whole_words() {
        assert_eq!(status("Ana", &[("Anabel Ruiz", true)]), SlotStatus::NotFound);
        assert_eq!(status("Hna.", &[("Ana", true)]), SlotStatus::NotFound);
        assert_eq!(status("Ana", &[]), SlotStatus::NotFound);
    }

    #[test]
    fn asks_when_more_than_one_person_fits() {
        let list = [("Ana López", true), ("Ana López García", true), ("José", true)];
        assert!(matches!(status("Ana López", &list), SlotStatus::Ambiguous { candidates } if candidates.len() == 2));
        assert!(matches!(
            status("Ana López", &[("Ana López", true), ("Ana López", true)]),
            SlotStatus::Ambiguous { candidates } if candidates.len() == 2
        ));
    }

    #[test]
    fn asks_when_zoom_shows_less_than_what_was_typed() {
        assert!(matches!(status("Ana López", &[("Ana", true)]), SlotStatus::Ambiguous { .. }));
    }

    #[test]
    fn nobody_takes_the_place_of_the_chosen_person() {
        let names = ["Ana".to_string()];
        let list = people(&[("Ana López", true), ("Ana Ruiz", true)]);
        let (lopez, ruiz) = (Candidate::from(&list[0]), Candidate::from(&list[1]));
        let chosen = [Some(ruiz.clone())];
        assert!(is_ready(resolve(&names, &chosen, &list).remove(0).status, "p1"));
        let gone = |candidates| SlotStatus::ChosenGone { participant: ruiz.clone(), candidates };
        assert_eq!(resolve(&names, &chosen, &list[..1])[0].status, gone(vec![lopez]));
        assert_eq!(resolve(&names, &chosen, &[])[0].status, gone(vec![]));

        let mut slots = resolve(&names, &chosen, &list[..1]);
        doubt_absences(&mut slots);
        assert_eq!(slots[0].status, SlotStatus::OutOfSight, "maybe they are still there");
    }

    #[test]
    fn never_offers_this_laptop() {
        let mut list = people(&[("Audio y Video", true), ("Ana", true)]);
        list[0].me = true;
        assert_eq!(resolve(&["Audio".into()], &[None], &list).remove(0).status, SlotStatus::NotFound);
        list[1].me = true;
        assert_eq!(resolve(&["Ana".into()], &[None], &list).remove(0).status, SlotStatus::NotFound);
    }

    #[test]
    fn a_doubted_person_is_never_ready() {
        let mut list = people(&[("iPhone", true), ("iPhone", true)]);
        for person in &mut list {
            person.doubt = Some("Hay otro participante con el mismo nombre.".into());
        }
        let slots = resolve(&["iPhone".into()], &[Some(Candidate::from(&list[1]))], &list);
        assert!(matches!(&slots[0].status, SlotStatus::Doubt { reason, .. } if reason.contains("mismo nombre")));
        assert!(slots[0].ready().is_none());
    }

    #[test]
    fn reports_camera_and_repeated_person() {
        assert!(matches!(status("Ana", &[("Ana", false)]), SlotStatus::CameraOff { .. }));
        let slots = resolve(&["Ana".into(), "López".into()], &[None, None], &people(&[("Ana López", true)]));
        assert!(slots[0].ready().is_some());
        assert!(matches!(slots[1].status, SlotStatus::SameAsOther { .. }));
    }
}
