//! Everybody the app has seen in Zoom or that somebody typed since it opened, so a report can leave this
//! computer without their names.

use std::collections::HashMap;

use super::*;
use crate::names::{words, SlotStatus};
use crate::platform::zoom_search::Wanted;
use crate::platform::{Result, ZoomController};

#[derive(Default)]
struct Person {
    /// Given the first time they appear in a report, and kept in the next ones.
    number: Option<u32>,
    /// With this name in Zoom, not only typed.
    seen: bool,
}

#[derive(Default)]
pub(super) struct KnownPeople {
    people: Vec<Person>,
    /// Exactly as it was written, and whose it is.
    texts: HashMap<String, usize>,
    /// The same without what `names` leaves out, so "Hno. José" and "jose" are one person.
    keys: HashMap<String, usize>,
    numbers: u32,
}

/// Part of a text, while the names in it are taken away.
enum Piece<'a> {
    Text(&'a str),
    Person(usize),
}

impl KnownPeople {
    fn add(&mut self, name: &str) -> Option<usize> {
        let name = name.trim();
        if name.is_empty() {
            return None;
        }
        if let Some(person) = self.texts.get(name) {
            return Some(*person);
        }
        let mut key = words(name);
        key.sort();
        // Something like "(iPhone)" has no words.
        let key = if key.is_empty() { name.to_lowercase() } else { key.join(" ") };
        let person = *self.keys.entry(key).or_insert_with(|| {
            self.people.push(Person::default());
            self.people.len() - 1
        });
        self.texts.insert(name.into(), person);
        Some(person)
    }

    pub fn typed(&mut self, names: &[String]) {
        for name in names {
            self.add(name);
        }
    }

    pub fn see(&mut self, person: &Candidate) {
        let Some(known) = self.add(&person.name) else { return };
        self.people[known].seen = true;
        if !self.texts.contains_key(&person.id) && !person.id.trim().is_empty() {
            self.texts.insert(person.id.clone(), known);
        }
    }

    fn see_all(&mut self, list: &ParticipantList) {
        for person in &list.people {
            if person.me {
                self.see(&Candidate { id: person.name.clone(), name: person.name.clone() });
            } else {
                self.see(&person.into());
            }
        }
    }

    /// Who each typed name turned out to be. One that already is somebody stays so: two people never
    /// become one.
    pub fn link(&mut self, slots: &[Slot]) {
        for slot in slots {
            let participant = match &slot.status {
                SlotStatus::Ready { participant }
                | SlotStatus::CameraOff { participant }
                | SlotStatus::Doubt { participant, .. }
                | SlotStatus::SameAsOther { participant } => participant,
                SlotStatus::Searching
                | SlotStatus::NotFound
                | SlotStatus::OutOfSight
                | SlotStatus::Ambiguous { .. }
                | SlotStatus::ChosenGone { .. } => continue,
            };
            let (Some(typed), Some(shown)) = (self.add(&slot.name), self.add(&participant.name)) else { continue };
            if typed == shown || self.people[typed].seen {
                continue;
            }
            self.texts
                .values_mut()
                .chain(self.keys.values_mut())
                .filter(|person| **person == typed)
                .for_each(|person| *person = shown);
            let numbers = [self.people[typed].number, self.people[shown].number];
            self.people[shown].number = numbers.into_iter().flatten().min();
        }
    }

    /// The text with "Persona 1", "Persona 2"… instead of the names.
    pub fn hide(&mut self, text: &str) -> String {
        let mut names: Vec<(&str, usize)> = self.texts.iter().map(|(name, person)| (name.as_str(), *person)).collect();
        // The longest first, so "Ana" does not break "Ana López".
        names.sort_by_key(|(name, _)| (std::cmp::Reverse(name.chars().count()), *name));
        let mut pieces = vec![Piece::Text(text)];
        for (name, person) in names {
            pieces = pieces.into_iter().flat_map(|piece| split(piece, name, person)).collect();
        }
        let mut hidden = String::with_capacity(text.len());
        for piece in pieces {
            match piece {
                Piece::Text(text) => hidden.push_str(text),
                Piece::Person(person) => {
                    let number = *self.people[person].number.get_or_insert_with(|| {
                        self.numbers += 1;
                        self.numbers
                    });
                    hidden.push_str(&format!("Persona {number}"));
                }
            }
        }
        hidden
    }
}

/// Takes a name out of a piece, only where it is not part of a longer word.
fn split<'a>(piece: Piece<'a>, name: &str, person: usize) -> Vec<Piece<'a>> {
    let Piece::Text(text) = piece else { return vec![piece] };
    let joined = |inside: Option<char>, outside: Option<char>| {
        inside.is_some_and(char::is_alphanumeric) && outside.is_some_and(char::is_alphanumeric)
    };
    let mut pieces = vec![];
    let mut done = 0;
    for (start, _) in text.match_indices(name) {
        let end = start + name.len();
        if joined(name.chars().next(), text[..start].chars().next_back())
            || joined(name.chars().next_back(), text[end..].chars().next())
        {
            continue;
        }
        pieces.push(Piece::Text(&text[done..start]));
        pieces.push(Piece::Person(person));
        done = end;
    }
    pieces.push(Piece::Text(&text[done..]));
    pieces
}

/// Notes everybody that Zoom shows, no matter who asks. The rest passes through.
pub(super) struct NotedZoom {
    pub zoom: Arc<dyn ZoomController>,
    pub people: Arc<Mutex<KnownPeople>>,
}

impl NotedZoom {
    fn note(&self, list: Result<ParticipantList>) -> Result<ParticipantList> {
        if let Ok(list) = &list {
            lock(&self.people).see_all(list);
        }
        list
    }
}

pub(super) fn lock(people: &Mutex<KnownPeople>) -> MutexGuard<'_, KnownPeople> {
    people.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

#[async_trait::async_trait]
impl ZoomController for NotedZoom {
    async fn in_meeting(&self, config: &Config) -> Result<bool> {
        self.zoom.in_meeting(config).await
    }
    async fn participants(&self, config: &Config) -> Result<ParticipantList> {
        self.note(self.zoom.participants(config).await)
    }
    async fn search(&self, config: &Config, wanted: &Wanted) -> Result<ParticipantList> {
        self.note(self.zoom.search(config, wanted).await)
    }
    async fn spotlighted(&self, config: &Config, id: &str) -> Result<bool> {
        self.zoom.spotlighted(config, id).await
    }
    async fn spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.zoom.spotlight(config, id).await
    }
    async fn add_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.zoom.add_spotlight(config, id).await
    }
    async fn remove_spotlight(&self, config: &Config, id: &str) -> Result<()> {
        self.zoom.remove_spotlight(config, id).await
    }
    async fn settle(&self) {
        self.zoom.settle().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(names: &[&str]) -> KnownPeople {
        let mut known = KnownPeople::default();
        for name in names {
            known.see(&Candidate { id: name.to_string(), name: name.to_string() });
        }
        known
    }

    fn ready(typed: &str, shown: &str) -> Slot {
        let participant = Candidate { id: shown.into(), name: shown.into() };
        Slot { name: typed.into(), status: SlotStatus::Ready { participant } }
    }

    #[test]
    fn the_longest_names_go_first_and_only_whole_words() {
        let mut known = seen(&["Ana", "Ana López", "Eva (iPad)"]);
        assert_eq!(
            known.hide("Ana López apagó la cámara. «Ana» no, Anabel y Mariana tampoco. Eva (iPad), Eva"),
            "Persona 1 apagó la cámara. «Persona 2» no, Anabel y Mariana tampoco. Persona 3, Eva"
        );
        assert_eq!(seen(&["Persona", "Ana"]).hide("Ana y Persona"), "Persona 1 y Persona 2", "never twice");
        assert_eq!(seen(&["José", "Ñ"]).hide("Josés, José. Ñandú, Ñ"), "Josés, Persona 1. Ñandú, Persona 2");
    }

    #[test]
    fn a_person_keeps_the_number_in_every_way_of_writing_them() {
        let mut known = seen(&["José Ramírez (iPhone)", "Luis"]);
        known.typed(&["Hno. jose ramirez".into(), " Rosa ".into(), "".into()]);
        assert_eq!(known.hide("Luis, Hno. jose ramirez"), "Persona 1, Persona 2");
        assert_eq!(known.hide("Rosa, José Ramírez (iPhone), Luis"), "Persona 3, Persona 2, Persona 1");
    }

    #[test]
    fn a_typed_name_is_who_it_turned_out_to_be() {
        let mut known = seen(&["Ana López", "Ana Ruiz", "Luis"]);
        known.typed(&["Ana".into()]);
        assert_eq!(known.hide("Luis, Ana"), "Persona 1, Persona 2");
        known.link(&[ready("Ana", "Ana López")]);
        assert_eq!(known.hide("Ana López, Ana"), "Persona 2, Persona 2");
        // The same word for somebody else, and somebody that was seen with that name.
        known.link(&[ready("Ana", "Ana Ruiz"), ready("Luis", "Ana Ruiz")]);
        assert_eq!(known.hide("Ana, Ana López, Ana Ruiz, Luis"), "Persona 2, Persona 2, Persona 3, Persona 1");
    }
}
