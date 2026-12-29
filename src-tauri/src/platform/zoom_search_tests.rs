//! Invented lists that move like the real one: a few rows in sight, and less than a row per notch.

use std::sync::Mutex;

use super::*;

type Change = fn(&mut Vec<Participant>);

struct List {
    people: Vec<Participant>,
    /// Rows in sight.
    sight: usize,
    /// In sixths of a row: each notch moves five.
    position: i64,
    wheels: usize,
    views: usize,
    /// The wheel does nothing.
    stuck: bool,
    /// How many people the title leaves out.
    uncounted: usize,
    /// What happens to the list right before a view, by its number.
    changes: Vec<(usize, Change)>,
}

struct Fake(Mutex<List>);

fn person(name: &str) -> Participant {
    Participant { id: name.into(), name: name.into(), me: name == "Sala", video_on: true, doubt: None }
}

/// "Sala" is this laptop, always the first one.
fn meeting(count: usize) -> Vec<Participant> {
    let mut people = vec![person("Sala")];
    people.extend((1..count).map(|number| person(&format!("P{number}"))));
    people
}

fn fake(people: Vec<Participant>, sight: usize) -> Fake {
    Fake(Mutex::new(List {
        people,
        sight,
        position: 0,
        wheels: 0,
        views: 0,
        stuck: false,
        uncounted: 0,
        changes: vec![],
    }))
}

impl Fake {
    fn list(&self) -> std::sync::MutexGuard<'_, List> {
        self.0.lock().unwrap()
    }

    async fn find(&self, memory: &mut Memory, wanted: Wanted) -> ParticipantList {
        search(self, memory, &wanted).await.unwrap()
    }
}

#[async_trait]
impl Panel for Fake {
    async fn view(&self) -> Result<ParticipantList> {
        let mut list = self.list();
        list.views += 1;
        let number = list.views;
        let changes: Vec<_> = list.changes.iter().filter(|(when, _)| *when == number).map(|(_, what)| *what).collect();
        for change in changes {
            change(&mut list.people);
        }
        let first = usize::try_from(list.position / 6).unwrap();
        let mut people: Vec<_> = list.people.iter().skip(first).take(list.sight).cloned().collect();
        doubt_repeated(&mut people);
        Ok(ParticipantList { people, total: Some(list.people.len() - list.uncounted), unsure: false })
    }

    async fn wheel(&self, notches: i32) -> Result<()> {
        let mut list = self.list();
        list.wheels += 1;
        if !list.stuck {
            let end = list.people.len().saturating_sub(list.sight) as i64 * 6;
            list.position = (list.position + i64::from(notches) * 5).clamp(0, end);
        }
        Ok(())
    }
}

fn wanted(id: &str) -> Wanted {
    Wanted::Person(id.into())
}

#[tokio::test]
async fn nothing_moves_when_everybody_is_in_sight() {
    let panel = fake(meeting(5), 20);
    for who in [Wanted::Everybody, Wanted::Me, wanted("P3"), wanted("Nadie")] {
        assert!(panel.find(&mut Memory::default(), who).await.complete());
    }
    assert_eq!(panel.list().wheels, 0);
}

#[tokio::test]
async fn sees_everybody_whatever_the_size_of_the_panel() {
    for count in [2, 3, 21, 50, 137] {
        for sight in [1, 2, 3, 5, 20] {
            let panel = fake(meeting(count), sight);
            let mut memory = Memory::default();
            for _ in 0..2 {
                let list = panel.find(&mut memory, Wanted::Everybody).await;
                assert!(list.complete(), "{count} people, {sight} in sight");
                assert_eq!(list.people, meeting(count), "{count} people, {sight} in sight");
                assert_eq!(panel.list().position, 0, "back at the top");
            }
        }
    }
}

#[tokio::test]
async fn a_big_meeting_takes_a_few_steps() {
    let panel = fake(meeting(50), 20);
    let mut memory = Memory::default();
    panel.find(&mut memory, Wanted::Everybody).await;
    let first = panel.list().views;
    let wheels = panel.list().wheels;
    assert!(first <= 6 && wheels <= 6, "{first} views, {wheels} wheels");
    // Knowing where somebody was, one move is enough.
    panel.list().views = 0;
    assert!(wanted("P40").is_in(&panel.find(&mut memory, wanted("P40")).await));
    assert_eq!(panel.list().views, 2);
    assert!(wanted("P5").is_in(&panel.find(&mut memory, wanted("P5")).await));
    assert_eq!(panel.list().views, 4);
}

#[tokio::test]
async fn stops_where_the_person_is() {
    for sight in [1, 3, 20] {
        let panel = fake(meeting(50), sight);
        for id in ["P49", "P1", "P30", "Sala"] {
            let list = panel.find(&mut Memory::default(), wanted(id)).await;
            assert!(wanted(id).is_in(&list), "{id}, {sight} in sight");
            assert!(list.people.len() <= sight);
            assert!(wanted(id).is_in(&panel.view().await.unwrap()), "still in sight");
        }
        assert!(Wanted::Me.is_in(&panel.find(&mut Memory::default(), Wanted::Me).await));
    }
}

#[tokio::test]
async fn somebody_who_is_not_there_needs_the_whole_list() {
    let panel = fake(meeting(50), 20);
    let list = panel.find(&mut Memory::default(), wanted("Nadie")).await;
    assert!(list.complete() && !wanted("Nadie").is_in(&list));

    panel.list().stuck = true;
    let list = panel.find(&mut Memory::default(), wanted("P49")).await;
    assert!(!list.complete(), "the wheel did nothing, so nobody knows");
}

#[tokio::test]
async fn a_wrong_memory_only_costs_time() {
    let panel = fake(meeting(50), 20);
    let mut memory = Memory::default();
    panel.find(&mut memory, Wanted::Everybody).await;
    // It moved far away from where it was.
    panel.list().people.swap(3, 48);
    assert!(wanted("P3").is_in(&panel.find(&mut memory, wanted("P3")).await));
    // What a notch moves, far from the truth in both ways.
    for (rows, notches) in [(20, 1), (1, 100)] {
        (memory.rows, memory.notches) = (rows, notches);
        assert!(panel.find(&mut memory, Wanted::Everybody).await.complete(), "{rows} rows in {notches} notches");
    }
}

#[tokio::test]
async fn repeated_names_are_doubts_even_far_apart() {
    let mut people = meeting(50);
    people[2] = person("iPhone");
    people[45] = person("iPhone");
    people[30] = person("Tablet");
    people[31] = person("Tablet");
    let list = fake(people, 10).find(&mut Memory::default(), Wanted::Everybody).await;
    assert!(list.complete());
    let doubted: Vec<&str> =
        list.people.iter().filter(|person| person.doubt.is_some()).map(|person| person.name.as_str()).collect();
    assert_eq!(doubted, ["iPhone", "Tablet", "Tablet", "iPhone"]);
}

#[tokio::test]
async fn a_list_that_changes_on_the_way_never_loses_somebody_in_silence() {
    // Somebody at the end goes up to a part that was already seen, and somebody else goes down. The
    // count is the same, so only the order can tell.
    let moves: Change = |people| {
        let up = people.pop().unwrap();
        people.insert(1, up);
        let down = people.remove(2);
        people.push(down);
    };
    for when in 1..12 {
        let panel = fake(meeting(50), 10);
        panel.list().changes = vec![(when, moves)];
        let list = panel.find(&mut Memory::default(), Wanted::Everybody).await;
        let missing = meeting(50).iter().any(|person| !wanted(&person.id).is_in(&list));
        assert!(!(list.complete() && missing), "change before view {when}");
    }
    // When it never stops, it is said.
    let panel = fake(meeting(50), 10);
    panel.list().changes = (1..60).map(|when| (when, moves)).collect();
    let list = panel.find(&mut Memory::default(), Wanted::Everybody).await;
    let missing = meeting(50).iter().any(|person| !wanted(&person.id).is_in(&list));
    assert!(!(list.complete() && missing));
}

#[tokio::test]
async fn somebody_who_joins_meanwhile_is_not_missed_in_silence() {
    for when in 1..12 {
        let panel = fake(meeting(50), 10);
        panel.list().changes = vec![(when, |people| people.insert(1, person("Nueva")))];
        let list = panel.find(&mut Memory::default(), wanted("Otra")).await;
        // It may have ended before anybody joined.
        let joined = panel.list().people.len() == 51;
        assert!(!joined || !list.complete() || wanted("Nueva").is_in(&list), "joined before view {when}");
    }
}

#[tokio::test]
async fn the_end_of_the_list_is_seen_even_if_the_count_is_reached_before() {
    // Somebody already seen leaves and somebody else joins at the end: the title says the same.
    let replaced: Change = |people| {
        people.remove(2);
        people.push(person("Nueva"));
    };
    for sight in [3, 5, 10, 20] {
        for when in 1..30 {
            let panel = fake(meeting(50), sight);
            panel.list().changes = vec![(when, replaced)];
            let list = panel.find(&mut Memory::default(), Wanted::Everybody).await;
            let joined =
                wanted("Nueva").is_in(&ParticipantList { people: panel.list().people.clone(), ..list.clone() });
            let missed = joined && !wanted("Nueva").is_in(&list);
            assert!(!(list.complete() && missed), "{sight} in sight, change before view {when}");
        }
    }
}

#[tokio::test]
async fn a_title_that_says_less_people_hides_nobody() {
    for sight in [3, 5, 20] {
        let panel = fake(meeting(50), sight);
        panel.list().uncounted = 4;
        let list = panel.find(&mut Memory::default(), Wanted::Everybody).await;
        assert!(wanted("P49").is_in(&list), "{sight} in sight");
        assert!(!list.complete(), "the count does not fit, so nobody is said to be missing");
    }
}
