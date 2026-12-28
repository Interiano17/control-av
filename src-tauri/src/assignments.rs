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

/// The list of the week after changing it.
#[derive(Debug, PartialEq)]
pub struct Changed {
    pub list: Vec<Vec<String>>,
    /// Where the file that was there went, if it was damaged.
    pub copy: Option<PathBuf>,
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

    /// The names of a week and, if the file is unusable, a warning to show.
    pub fn load(&self, week: &str) -> (Vec<Vec<String>>, Option<String>) {
        match storage::load_json::<Weeks>(&self.path) {
            Loaded::Ok(mut weeks) => (weeks.remove(week).unwrap_or_default(), None),
            Loaded::Missing => (vec![], None),
            Loaded::Damaged => (
                vec![],
                Some(
                    "El archivo de nombres guardados está dañado. La lista aparece vacía y el archivo no se ha tocado. Al guardar nombres se apartará una copia."
                        .into(),
                ),
            ),
        }
    }

    pub fn add(&self, week: &str, names: &[String]) -> Result<Changed, String> {
        let names = clean_names(names)?;
        self.change(week, |list| {
            if !list.contains(&names) {
                list.push(names);
            }
        })
    }

    pub fn remove(&self, week: &str, names: &[String]) -> Result<Changed, String> {
        self.change(week, |list| list.retain(|saved| saved != names))
    }

    fn change(&self, week: &str, edit: impl FnOnce(&mut Vec<Vec<String>>)) -> Result<Changed, String> {
        let (mut weeks, usable) = match storage::load_json::<Weeks>(&self.path) {
            Loaded::Ok(weeks) => (weeks, true),
            Loaded::Missing => (Weeks::new(), true),
            Loaded::Damaged => (Weeks::new(), false),
        };
        edit(weeks.entry(week.to_string()).or_default());
        while weeks.len() > WEEKS_KEPT {
            weeks.pop_first();
        }
        let copy = if usable {
            storage::save_json(&self.path, &weeks).map(|()| None)
        } else {
            storage::replace_unusable(&self.path, &weeks).map(Some)
        }
        .map_err(|error| format!("No se pudieron guardar los nombres: {error}"))?;
        Ok(Changed { list: weeks.remove(week).unwrap_or_default(), copy })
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
        assert_eq!(file.load("2026-W51"), (vec![names(&["Ana López", "José"])], None));
        assert_eq!(file.load("2026-W52"), (vec![names(&["Carlos"])], None));
        let changed = file.remove("2026-W52", &names(&["Carlos"])).unwrap();
        assert_eq!(changed, Changed { list: vec![], copy: None });
    }

    #[test]
    fn a_damaged_file_is_reported_and_never_lost() {
        let dir = storage::test_dir();
        let path = dir.join("assignments.json");
        std::fs::write(&path, "[ roto").unwrap();
        let file = AssignmentsFile::new(&dir);
        let (list, warning) = file.load("2026-W51");
        assert!(list.is_empty() && warning.unwrap().contains("dañado"));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "[ roto");

        let changed = file.add("2026-W51", &names(&["Ana"])).unwrap();
        assert_eq!(changed.list, [names(&["Ana"])]);
        assert_eq!(std::fs::read_to_string(changed.copy.expect("a copy")).unwrap(), "[ roto");
        assert_eq!(file.load("2026-W51"), (vec![names(&["Ana"])], None));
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
        assert!(file.load("2026-W02").0.is_empty());
        assert!(!file.load("2026-W03").0.is_empty());
    }
}
