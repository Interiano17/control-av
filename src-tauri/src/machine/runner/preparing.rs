//! Who takes part in the assignment being prepared: whether they are in the meeting and with the
//! camera on. In a big meeting the list of Zoom has to move for that, so it moves as little as possible:
//! once at the beginning to see everybody, and then only to where the people of the assignment are.

use std::collections::HashMap;

use tokio::time::Instant;

use super::*;
use crate::log_file::Kind;
use crate::names::SlotStatus;
use crate::platform::zoom_search::Wanted;
use crate::platform::{PlatformError, ZoomController};

/// How long what was seen of somebody out of sight is good, while their camera is expected.
const WAITING: Duration = Duration::from_secs(6);
/// The same for somebody who is ready.
const READY: Duration = Duration::from_secs(20);
/// Before looking again for somebody who was not there: after people came or left, and in any case,
/// because they may have changed their name.
const AFTER_CHANGE: Duration = Duration::from_secs(10);
const ANYWAY: Duration = Duration::from_secs(30);
/// After reading the panel Zoom rests this many times what it took, within these limits.
const REST_TIMES: u32 = 4;
const REST: (Duration, Duration) = (Duration::from_secs(2), Duration::from_secs(15));

/// Everybody in the meeting, put together from what was seen in different moments.
#[derive(Debug)]
pub struct Roster {
    /// The "Preparar" it was made for.
    preparation: u64,
    list: ParticipantList,
    /// When the whole list was gone through.
    scanned: Instant,
    /// Since then somebody came or left, so the ones out of sight may be others.
    changed: bool,
    seen: HashMap<String, Instant>,
}

impl Roster {
    fn new(preparation: u64, list: ParticipantList, now: Instant) -> Self {
        let seen = list.people.iter().map(|person| (person.id.clone(), now)).collect();
        Self { preparation, scanned: now, changed: false, list, seen }
    }

    /// Brings up to date the ones in sight.
    fn see(&mut self, view: &ParticipantList, now: Instant) {
        let is_new = |person: &Participant| self.list.people.iter().all(|other| other.id != person.id);
        // The number may go back to what it was with other people, so what was seen once is remembered.
        if view.total != self.list.total || view.people.iter().any(is_new) {
            self.changed = true;
            self.list.unsure = true;
        }
        self.list.total = view.total;
        for person in &view.people {
            self.seen.insert(person.id.clone(), now);
            let count = |list: &ParticipantList| list.people.iter().filter(|other| other.id == person.id).count();
            match (count(&self.list), count(view)) {
                (0, _) => self.list.people.push(person.clone()),
                // With two people of the same name, the view may show only one of them.
                (known, now) if known > now => {}
                _ => {
                    let same = self.list.people.iter_mut().filter(|other| other.id == person.id);
                    same.for_each(|other| *other = person.clone());
                }
            }
        }
    }

    /// How going through the list went, without names: it tells a wrong name from a list seen by halves.
    fn summary(&self) -> String {
        let total = self.list.total.map_or("no se sabe cuántas".into(), |total| total.to_string());
        let end = if self.list.complete() { "completa" } else { "incompleta" };
        format!("Lista de Zoom recorrida: el título dice {total}, vistas {}, {end}", self.list.people.len())
    }

    fn forget(&mut self, id: &str) {
        self.list.people.retain(|person| person.id != id);
        self.list.unsure = true;
    }

    /// Whether to go through the whole list again, because somebody is missing.
    fn needs_scan(&self, slots: &[Slot], now: Instant) -> bool {
        let wait = if self.changed { AFTER_CHANGE } else { ANYWAY };
        slots.iter().any(Slot::is_missing) && now - self.scanned >= wait
    }

    /// The person of the assignment not seen for the longest time, if it is time to look again.
    fn next_to_see(&self, slots: &[Slot], now: Instant) -> Option<String> {
        let due = |slot: &Slot| {
            let (person, good) = match &slot.status {
                SlotStatus::CameraOff { participant } => (participant, WAITING),
                SlotStatus::Ready { participant } => (participant, READY),
                _ => return None,
            };
            let age = self.seen.get(&person.id).map_or(Duration::MAX, |seen| now - *seen);
            (age >= good).then(|| (age, person.id.clone()))
        };
        slots.iter().filter_map(due).max_by_key(|(age, _)| *age).map(|(_, id)| id)
    }
}

pub struct Reading {
    /// With the list comes the reason why it could not be brought up to date, if any.
    pub people: Result<(ParticipantList, Option<PlatformError>), PlatformError>,
    /// What reading the panel took. Moving the list does not count: that already has its own rests.
    pub(super) took: Duration,
}

impl Reading {
    /// Zoom did not answer at some point of it.
    pub(super) fn ran_out_of_time(&self) -> bool {
        let error = match &self.people {
            Ok((_, problem)) => problem.as_ref(),
            Err(error) => Some(error),
        };
        matches!(error, Some(PlatformError::NoAnswer(_)))
    }

    /// Until the next one, so that reading does not keep Zoom busy all the time.
    fn rest(&self) -> Duration {
        (self.took * REST_TIMES).clamp(REST.0, REST.1)
    }
}

/// Who is in the meeting, moving the list of Zoom only if it does not fit in its panel. `who` says how
/// the people of the assignment are, given who is there.
pub async fn read_people(
    zoom: &dyn ZoomController,
    config: &Config,
    preparation: u64,
    who: &(dyn Fn(&[Participant]) -> Vec<Slot> + Sync),
    known: &mut Option<Roster>,
) -> Reading {
    let start = Instant::now();
    let view = within(config.timing.one_look(), zoom.participants(config)).await;
    let took = start.elapsed();
    let people = match view {
        Ok(view) => complete(zoom, config, preparation, view, who, known).await,
        Err(error) => Err(error),
    };
    Reading { people, took }
}

/// Everybody, given the ones in sight.
async fn complete(
    zoom: &dyn ZoomController,
    config: &Config,
    preparation: u64,
    view: ParticipantList,
    who: &(dyn Fn(&[Participant]) -> Vec<Slot> + Sync),
    known: &mut Option<Roster>,
) -> Result<(ParticipantList, Option<PlatformError>), PlatformError> {
    let limit = config.timing.one_look() + config.timing.search();
    if view.complete() {
        *known = None;
        return Ok((view, None));
    }
    let roster = match known {
        Some(roster) if roster.preparation == preparation => roster,
        _ => {
            let list = within(limit, zoom.search(config, &Wanted::Everybody)).await?;
            return Ok((known.insert(Roster::new(preparation, list, Instant::now())).list.clone(), None));
        }
    };
    let now = Instant::now();
    roster.see(&view, now);
    let slots = who(&roster.list.people);
    let mut problem = None;
    // If the list cannot move now, what is known is still good: the steps look for each person again.
    if roster.needs_scan(&slots, now) {
        match within(limit, zoom.search(config, &Wanted::Everybody)).await {
            Ok(list) => *roster = Roster::new(preparation, list, Instant::now()),
            Err(error) => problem = Some(error),
        }
    } else if let Some(id) = roster.next_to_see(&slots, now) {
        let wanted = Wanted::Person(id.clone());
        match within(limit, zoom.search(config, &wanted)).await {
            Ok(view) if wanted.is_in(&view) => roster.see(&view, Instant::now()),
            Ok(list) if list.complete() => *roster = Roster::new(preparation, list, Instant::now()),
            Ok(_) => roster.forget(&id),
            Err(error) => problem = Some(error),
        }
    }
    Ok((roster.list.clone(), problem))
}

/// The slots of the assignment, given who is in the meeting.
pub fn slots_for(names: &[String], chosen: &[Option<Candidate>], list: &ParticipantList) -> Vec<Slot> {
    let mut slots = resolve(names, chosen, &list.people);
    if !list.complete() {
        doubt_absences(&mut slots);
    }
    slots
}

impl Engine {
    /// Reads who is there while an assignment is being prepared. A button stops it: the sequence
    /// needs the list for itself.
    pub(super) async fn refresh_slots(&self) {
        let mut roster = self.roster.lock().await;
        let mut interrupted = std::pin::pin!(self.interrupt.notified());
        // From now on, so that a button pressed right after the next check is not missed.
        interrupted.as_mut().enable();
        let Some(zoom) = &self.platform.zoom else { return };
        let (config, names, chosen, preparation) = {
            let inner = self.inner();
            let early = inner.people_due.is_some_and(|due| Instant::now() < due);
            if inner.running.is_some() || inner.state != AppState::AssignmentPreparing || early {
                return;
            }
            (inner.config.clone(), inner.names.clone(), inner.chosen.clone(), inner.preparation)
        };
        let who = |people: &[Participant]| resolve(&names, &chosen, people);
        let scanned = roster.as_ref().map(|roster| roster.scanned);
        let read = tokio::select! {
            read = read_people(zoom.as_ref(), &config, preparation, &who, &mut roster) => read,
            () = &mut interrupted => return,
        };
        self.inner().measure_reading(&read);
        if let Some(roster) = roster.as_ref().filter(|roster| Some(roster.scanned) != scanned) {
            self.log_file.write(Kind::Note, &roster.summary());
        }
        let due = Instant::now() + read.rest();
        let (list, problem) = match read.people {
            Ok((list, problem)) => (Some(list), problem),
            Err(error) => (None, Some(error)),
        };
        let problem = problem.map(|error| error.to_string());
        let changed = {
            let mut inner = self.inner();
            // The state may have moved on while reading.
            if inner.preparation != preparation
                || inner.state != AppState::AssignmentPreparing
                || inner.running.is_some()
            {
                return;
            }
            // Somebody chosen while reading does not wait.
            inner.people_due = (inner.chosen == chosen).then_some(due);
            let before = (inner.slots.clone(), inner.people_problem.clone(), inner.can(Action::StartAssignment));
            // Without a reading, what was known stays. After the second one the assignment cannot start.
            if let Some(list) = list {
                inner.slots = slots_for(&names, &inner.chosen, &list);
                known_people::lock(&self.people).link(&inner.slots);
                inner.people = list;
                inner.people_failures = 0;
            } else {
                inner.people_failures += 1;
            }
            if let Some(problem) = problem.as_ref().filter(|_| inner.people_problem != problem) {
                inner.add_log(LogLevel::Error, format!("No se pudo revisar la lista de Zoom. {problem}"));
            }
            inner.people_problem = problem;
            before != (inner.slots.clone(), inner.people_problem.clone(), inner.can(Action::StartAssignment))
        };
        if changed {
            self.emit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(people: &[(&str, bool)], total: usize) -> ParticipantList {
        let person = |(name, video_on): &(&str, bool)| Participant {
            id: (*name).into(),
            name: (*name).into(),
            me: false,
            video_on: *video_on,
            doubt: None,
        };
        ParticipantList { people: people.iter().map(person).collect(), total: Some(total), unsure: false }
    }

    fn slots(roster: &Roster, names: &[&str]) -> Vec<Slot> {
        let names: Vec<String> = names.iter().map(|name| name.to_string()).collect();
        resolve(&names, &[], &roster.list.people)
    }

    #[tokio::test(start_paused = true)]
    async fn goes_from_one_person_to_the_other() {
        let start = Instant::now();
        let mut roster = Roster::new(1, list(&[("Ana", false), ("Luis", false), ("Eva", true)], 3), start);
        let next = |roster: &Roster, after: u64| {
            roster.next_to_see(&slots(roster, &["Ana", "Luis"]), start + Duration::from_secs(after))
        };
        assert_eq!(next(&roster, 5), None, "just seen");
        roster.see(&list(&[("Ana", false)], 3), start + Duration::from_secs(5));
        assert_eq!(next(&roster, 6).as_deref(), Some("Luis"));
        roster.see(&list(&[("Luis", false)], 3), start + Duration::from_secs(6));
        assert_eq!(next(&roster, 11).as_deref(), Some("Ana"));
        roster.see(&list(&[("Ana", true)], 3), start + Duration::from_secs(11));
        assert_eq!(next(&roster, 12).as_deref(), Some("Luis"));
        roster.see(&list(&[("Luis", true)], 3), start + Duration::from_secs(12));
        assert_eq!(next(&roster, 25), None, "ready people are looked at less often");
        assert_eq!(next(&roster, 31).as_deref(), Some("Ana"));
    }

    #[tokio::test(start_paused = true)]
    async fn looks_again_for_somebody_missing_but_not_all_the_time() {
        let start = Instant::now();
        let mut roster = Roster::new(1, list(&[("Ana", true)], 1), start);
        let scan = |roster: &Roster, after: u64, name: &str| {
            roster.needs_scan(&slots(roster, &[name]), start + Duration::from_secs(after))
        };
        assert!(!scan(&roster, 29, "Luis") && scan(&roster, 30, "Luis"));
        assert!(!scan(&roster, 60, "Ana"), "nobody is missing");
        roster.see(&list(&[("Ana", true)], 2), start);
        assert!(!scan(&roster, 9, "Luis") && scan(&roster, 10, "Luis"));
        assert!(!roster.list.complete(), "somebody joined and was not seen");
    }

    #[tokio::test(start_paused = true)]
    async fn a_repeated_name_stays_a_doubt_when_only_one_is_in_sight() {
        let mut everybody = list(&[("iPhone", true), ("Ana", true), ("iPhone", true)], 3);
        crate::platform::zoom_panel::doubt_repeated(&mut everybody.people);
        let mut roster = Roster::new(1, everybody, Instant::now());
        roster.see(&list(&[("iPhone", true)], 3), Instant::now());
        assert_eq!(roster.list.people.iter().filter(|person| person.doubt.is_some()).count(), 2);
    }
}
