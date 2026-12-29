//! How the participants list of Zoom is gone through. Zoom only gives the rows in sight, so the list
//! is moved with the wheel and what is seen in each place is put together. The same rules move the
//! real panel and the simulated one.
//!
//! Finding somebody is enough to stop. Saying that somebody is *not* there needs the whole list: as
//! many people as Zoom says there are, without any sign that the list changed on the way.

use std::collections::HashSet;

use async_trait::async_trait;

use crate::platform::zoom_panel::doubt_repeated;
use crate::platform::{Participant, ParticipantList, Result};

/// The panel, as something that shows a few rows and moves.
#[async_trait]
pub trait Panel: Send + Sync {
    /// Who is in sight now.
    async fn view(&self) -> Result<ParticipantList>;
    /// Turns the wheel over the list, down if positive, and waits for Zoom to show the new rows.
    async fn wheel(&self, notches: i32) -> Result<()>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Wanted {
    Everybody,
    /// This laptop, as Zoom marks it.
    Me,
    Person(String),
}

impl Wanted {
    pub fn is_in(&self, list: &ParticipantList) -> bool {
        match self {
            Self::Everybody => false,
            Self::Me => list.people.iter().any(|person| person.me),
            Self::Person(id) => list.people.iter().any(|person| person.id == *id),
        }
    }
}

/// Times the list is gone through before leaving it as not known.
const PASSES: usize = 2;
/// Only stops a list that never ends.
const MAX_STEPS: usize = 200;
/// The first time, before knowing how much a notch moves. It never skipped a row with the real Zoom.
const FIRST_NOTCHES: i32 = 3;
const MAX_NOTCHES: i32 = 200;
/// Part of the rows in sight that each step moves. The rest is there to join it to the one before.
const PAGE_PART: f64 = 0.7;

/// What was learned the last time, to go faster. It never decides who is there.
#[derive(Debug, Default)]
pub struct Memory {
    order: Vec<String>,
    /// Rows moved, and the notches it took.
    rows: usize,
    notches: usize,
}

impl Memory {
    fn learn(&mut self, rows: usize, notches: i32) {
        self.rows += rows;
        self.notches += notches.unsigned_abs() as usize;
    }

    /// Notches to move this many rows, or `None` if it is not known yet.
    fn notches_for(&self, rows: f64) -> Option<i32> {
        if self.rows == 0 || self.notches == 0 {
            return None;
        }
        let notches = rows * self.notches as f64 / self.rows as f64;
        Some((notches as i32).clamp(-MAX_NOTCHES, MAX_NOTCHES))
    }

    /// Enough to reach the top from anywhere.
    fn all_the_way_up(&self, people: usize) -> i32 {
        let rows = people as f64 * 1.5 + 5.0;
        -self.notches_for(rows).unwrap_or(rows as i32 * 2).clamp(1, MAX_NOTCHES)
    }

    /// From what is in sight to where that person was, in the middle of the panel.
    fn jump(&self, view: &[String], id: &str) -> Option<i32> {
        let place = |id: &str| self.order.iter().position(|other| other == id);
        let (from, to) = (place(view.first()?)? as f64, place(id)? as f64);
        self.notches_for(to - from - view.len() as f64 / 2.0).filter(|notches| *notches != 0)
    }
}

fn ids(list: &ParticipantList) -> Vec<String> {
    list.people.iter().map(|person| person.id.clone()).collect()
}

/// How many rows `next` is below `before`, if the rows they share are the same and in the same order.
fn shift(before: &[String], next: &[String]) -> Option<usize> {
    if next.is_empty() {
        return None;
    }
    (0..before.len()).find(|shift| before[*shift..].iter().zip(next).all(|(a, b)| a == b))
}

/// What one trip from the top to the bottom saw.
struct Seen {
    people: Vec<Participant>,
    /// The last rows added: the ones the next view is joined to.
    tail: Vec<String>,
    /// Names seen twice at the same time, so there really are two.
    together: HashSet<String>,
    /// Every view followed the one before.
    in_order: bool,
}

impl Seen {
    fn new(view: &ParticipantList) -> Self {
        let mut seen = Self { people: view.people.clone(), tail: ids(view), together: HashSet::new(), in_order: true };
        seen.note_repeated(&view.people);
        seen
    }

    fn note_repeated(&mut self, people: &[Participant]) {
        let mut once = HashSet::new();
        self.together.extend(people.iter().map(|person| &person.id).filter(|id| !once.insert(*id)).cloned());
    }

    /// Returns how many rows it adds.
    fn add(&mut self, view: &ParticipantList, shift: Option<usize>) -> usize {
        self.note_repeated(&view.people);
        let before = self.people.len();
        match shift {
            Some(shift) if self.in_order => {
                let start = before - (self.tail.len() - shift);
                for (index, person) in view.people.iter().enumerate() {
                    match self.people.get_mut(start + index) {
                        Some(known) => *known = person.clone(),
                        None => self.people.push(person.clone()),
                    }
                }
                self.tail = self.people[start..].iter().map(|person| person.id.clone()).collect();
            }
            // The list changed on the way, so only the names tell who is new.
            _ => {
                self.in_order = false;
                for person in &view.people {
                    match self.people.iter_mut().find(|known| known.id == person.id) {
                        Some(known) => *known = person.clone(),
                        None => self.people.push(person.clone()),
                    }
                }
                self.tail = ids(view);
            }
        }
        self.people.len() - before
    }

    /// Whether a name is in two places that were never in sight at the same time. There may be two
    /// people, or one that Zoom moved.
    fn maybe_moved(&self) -> bool {
        let mut once = HashSet::new();
        self.people.iter().any(|person| !once.insert(&person.id) && !self.together.contains(&person.id))
    }
}

enum Trip {
    Found(ParticipantList),
    Finished { list: ParticipantList, clear: bool },
}

/// Moves the list until `wanted` is in sight, and returns what is in sight then. Otherwise returns
/// everybody, from the top, with the list back at the top. Nothing moves if everybody is in sight.
pub async fn search(panel: &dyn Panel, memory: &mut Memory, wanted: &Wanted) -> Result<ParticipantList> {
    let mut view = panel.view().await?;
    if wanted.is_in(&view) || view.complete() {
        return Ok(view);
    }
    if let Wanted::Person(id) = wanted {
        if let Some(notches) = memory.jump(&ids(&view), id) {
            panel.wheel(notches).await?;
            view = panel.view().await?;
            if wanted.is_in(&view) {
                return Ok(view);
            }
        }
    }

    let mut before: Option<Vec<String>> = None;
    let mut last = view.clone();
    for pass in 0..PASSES {
        // This laptop is the first one in Zoom. If it were not, the trip would come up short and the
        // second one does not take it for granted.
        let at_top = pass == 0 && view.people.first().is_some_and(|person| person.me);
        if !at_top {
            view = go_to_top(panel, memory, view).await?;
        }
        let (list, clear) = match go_down(panel, memory, view.clone(), wanted).await? {
            Trip::Found(view) => return Ok(view),
            Trip::Finished { list, clear } => (list, clear),
        };
        let whole = list.total == Some(list.people.len());
        let names = ids(&list);
        memory.order.clone_from(&names);
        if whole && (clear || before.as_ref() == Some(&names)) {
            panel.wheel(memory.all_the_way_up(names.len())).await?;
            return Ok(list);
        }
        before = Some(names);
        last = list;
    }
    panel.wheel(memory.all_the_way_up(last.people.len())).await?;
    Ok(ParticipantList { unsure: true, ..last })
}

async fn go_to_top(panel: &dyn Panel, memory: &Memory, mut view: ParticipantList) -> Result<ParticipantList> {
    for _ in 0..MAX_STEPS {
        panel.wheel(memory.all_the_way_up(view.total.unwrap_or(view.people.len()))).await?;
        let next = panel.view().await?;
        if ids(&next) == ids(&view) {
            return Ok(next);
        }
        view = next;
    }
    Ok(view)
}

async fn go_down(panel: &dyn Panel, memory: &mut Memory, top: ParticipantList, wanted: &Wanted) -> Result<Trip> {
    if wanted.is_in(&top) {
        return Ok(Trip::Found(top));
    }
    let total_before = top.total;
    let mut total = top.total;
    let mut same_total = true;
    let mut seen = Seen::new(&top);
    let mut page = top.people.len();
    let mut still = 0;
    // Once a step was too long, none of this trip is longer than what came after it.
    let mut longest = MAX_NOTCHES;
    for _ in 0..MAX_STEPS {
        // Without anything new twice in a row, it is the end. Once may be Zoom taking its time, unless
        // everybody was already counted. The count alone is not the end: somebody seen above may have
        // left, and the ones who joined are below.
        let counted = total.is_some_and(|total| seen.people.len() >= total);
        if still == 2 || (still == 1 && counted) {
            break;
        }
        let mut notches = memory.notches_for(page as f64 * PAGE_PART).unwrap_or(FIRST_NOTCHES).clamp(1, longest);
        let planned = notches;
        panel.wheel(notches).await?;
        let (next, moved) = loop {
            let next = panel.view().await?;
            if wanted.is_in(&next) {
                memory.order = seen.people.iter().map(|person| person.id.clone()).collect();
                let new = ids(&next).into_iter().filter(|id| !memory.order.contains(id)).collect::<Vec<_>>();
                memory.order.extend(new);
                return Ok(Trip::Found(next));
            }
            let moved = shift(&seen.tail, &ids(&next));
            let shared = ids(&next).iter().any(|id| seen.tail.contains(id));
            if moved.is_some() || shared || notches == 1 {
                break (next, moved);
            }
            // It went too far and some row may have been skipped: back up, to half of the way.
            memory.learn(page, notches);
            let half = notches / 2;
            panel.wheel(half - notches).await?;
            notches = half;
            longest = half;
        };
        total = next.total;
        same_total &= total == total_before;
        page = next.people.len();
        let new = seen.add(&next, moved);
        // After going back up there is more below, even if nothing new is in sight yet.
        still = if new == 0 && notches == planned { still + 1 } else { 0 };
        // At the end the list moves less than the wheel, and that teaches nothing.
        let more = total.is_some_and(|total| seen.people.len() < total);
        if let Some(rows) = moved.filter(|rows| *rows > 0 && more) {
            memory.learn(rows, notches);
        }
    }
    let clear = seen.in_order && same_total && !seen.maybe_moved();
    let mut people = seen.people;
    doubt_repeated(&mut people);
    Ok(Trip::Finished { list: ParticipantList { people, total, unsure: false }, clear })
}

#[cfg(test)]
#[path = "zoom_search_tests.rs"]
mod tests;
