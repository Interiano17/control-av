//! Names saved for this week's assignments, kept apart from the settings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use chrono::{Datelike, Local, NaiveDate};

use crate::storage::{self, Loaded};

const WEEKS_KEPT: usize = 8;

type Weeks = BTreeMap<String, Vec<Vec<String>>>;

pub struct AssignmentsFile {
    path: PathBuf,
}

pub fn week_key(date: NaiveDate) -> String {
    let week = date.iso_week();
    format!("{}-W{:02}", week.year(), week.week())
}

pub fn this_week() -> String {
    week_key(Local::now().date_naive())
}

/// Trims names and drops empty ones. An assignment has one or two people.
pub fn clean_names(names: &[String]) -> Result<Vec<String>, String> {
    let names: Vec<String> = names.iter().map(|name| name.trim().to_string()).filter(|name| !name.is_empty()).collect();
    match names.len() {
        0 => Err("Escribe al menos un nombre.".into()),
        1 | 2 => Ok(names),
        _ => Err("Una asignación puede tener 1 o 2 personas.".into()),
    }
}

impl AssignmentsFile {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join("assignments.json") }
    }

    fn read(&self) -> Weeks {
        match storage::load_json(&self.path) {
            Loaded::Ok(weeks) => weeks,
            _ => Weeks::new(),
        }
    }

    pub fn list(&self, week: &str) -> Vec<Vec<String>> {
        self.read().remove(week).unwrap_or_default()
    }

    pub fn add(&self, week: &str, names: &[String]) -> Result<Vec<Vec<String>>, String> {
        let names = clean_names(names)?;
        self.change(week, |list| {
            if !list.contains(&names) {
                list.push(names);
            }
        })
    }

    pub fn remove(&self, week: &str, names: &[String]) -> Result<Vec<Vec<String>>, String> {
        self.change(week, |list| list.retain(|saved| saved != names))
    }

    fn change(&self, week: &str, edit: impl FnOnce(&mut Vec<Vec<String>>)) -> Result<Vec<Vec<String>>, String> {
        let failed = |error: std::io::Error| format!("No se pudieron guardar los nombres: {error}");
        if let Loaded::Damaged = storage::load_json::<Weeks>(&self.path) {
            storage::set_aside(&self.path).map_err(failed)?;
        }
        let mut weeks = self.read();
        edit(weeks.entry(week.to_string()).or_default());
        while weeks.len() > WEEKS_KEPT {
            weeks.pop_first();
        }
        storage::save_json(&self.path, &weeks).map_err(failed)?;
        Ok(weeks.remove(week).unwrap_or_default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn the_week_follows_the_iso_calendar() {
        assert_eq!(week_key(NaiveDate::from_ymd_opt(2026, 12, 19).unwrap()), "2026-W51");
        assert_eq!(week_key(NaiveDate::from_ymd_opt(2027, 1, 1).unwrap()), "2026-W53");
    }

    #[test]
    fn names_are_saved_per_week_without_duplicates() {
        let file = AssignmentsFile::new(&storage::test_dir());
        file.add("2026-W51", &names(&[" Ana López ", "", "José"])).unwrap();
        file.add("2026-W51", &names(&["Ana López", "José"])).unwrap();
        file.add("2026-W52", &names(&["Carlos"])).unwrap();
        assert_eq!(file.list("2026-W51"), [names(&["Ana López", "José"])]);
        assert_eq!(file.list("2026-W52"), [names(&["Carlos"])]);
        assert!(file.remove("2026-W52", &names(&["Carlos"])).unwrap().is_empty());
    }

    #[test]
    fn one_or_two_people_only() {
        assert!(clean_names(&names(&[" ", ""])).is_err());
        assert!(clean_names(&names(&["a", "b", "c"])).is_err());
    }

    #[test]
    fn old_weeks_are_dropped() {
        let file = AssignmentsFile::new(&storage::test_dir());
        for week in 1..=10 {
            file.add(&format!("2026-W{week:02}"), &names(&["Ana"])).unwrap();
        }
        assert!(file.list("2026-W02").is_empty());
        assert!(!file.list("2026-W03").is_empty());
    }
}
