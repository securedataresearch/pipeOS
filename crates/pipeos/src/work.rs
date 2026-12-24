//! What a box says about its own work, to its cluster page and to the other
//! boxes of its cluster (`docs/cluster.md` section 6): names, sizes and
//! times. Nothing here reads what is in a file, and why something failed is
//! left to the box's own pages, since that can name what is in one.

use std::ffi::CString;
use std::fs;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

pub use door::ListedJob as Task;
use door::{Account, Job, Person, Request, Response, Role};
use serde::{Deserialize, Serialize};

use crate::asks::{Asks, NOT_AN_ANSWER};

/// The most waiting reviews one box says.
const MOST_WAITING: usize = 50;

/// One box's jobs, what waits there for review, and its notices.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Work {
    pub jobs: Vec<Task>,
    pub waiting: Vec<Review>,
    /// What went wrong, a sentence each.
    pub notices: Vec<String>,
}

impl Work {
    /// What of it somebody with this role on the box sees: notices anyone,
    /// what waits a Reviewer or an Owner, and jobs an Owner.
    pub fn for_role(mut self, role: Role) -> Self {
        if role == Role::Viewer {
            self.waiting.clear();
        }
        if role != Role::Owner {
            self.jobs.clear();
        }
        self
    }
}

/// Who has this account, of the box with the id `here`.
pub fn person(account: &Account, here: &str) -> Person {
    Person {
        name: account.name.clone(),
        made_on: account.from.clone().unwrap_or_else(|| here.into()),
    }
}

/// Whether two are one person. A name is one however it is typed.
pub fn same_person(one: &Person, other: &Person) -> bool {
    one.made_on == other.made_on && one.name.to_lowercase() == other.name.to_lowercase()
}

/// A result that waits for somebody to approve it.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Review {
    pub job: String,
    /// The second the run started.
    pub run: u64,
}

/// A file, by name.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Named {
    pub name: String,
    pub bytes: u64,
}

fn jobs(door: &Asks) -> Result<(Vec<Job>, PathBuf), String> {
    match door.ask(&Request::Jobs {})? {
        Response::Jobs { jobs, results } => Ok((jobs, results.into())),
        _ => Err(NOT_AN_ANSWER.into()),
    }
}

/// This box's, as it is now.
pub fn of(door: &Asks) -> Result<Work, String> {
    let (jobs, results) = jobs(door)?;
    let mut notices: Vec<String> = jobs
        .iter()
        .filter(|job| job.runs.first().is_some_and(|last| last.problem.is_some()))
        .map(|job| format!("The job {} did not work", job.name))
        .collect();
    if let Some((free, whole)) = room(&results)
        && nearly_full(free, whole)
    {
        notices.push("The disk is nearly full".into());
    }
    if let Ok(Response::Versions { tried, .. }) = door.ask(&Request::Versions {})
        && let Some(last) = tried.last().filter(|last| !last.kept)
    {
        notices.push(format!("Version {} was rejected", last.version));
    }
    if let Ok(Response::Clock { wrong: Some(_), .. }) = door.ask(&Request::Clock {}) {
        notices.push("The clock is wrong".into());
    }
    if let Ok(Response::Backup { last: Some(last), .. }) = door.ask(&Request::Backup {})
        && last.problem.is_some()
    {
        notices.push("The last backup did not work".into());
    }
    let waiting = runs(&results.join("held"), MOST_WAITING);
    Ok(Work {
        jobs: jobs
            .into_iter()
            .map(|job| Task {
                name: job.name,
                next: job.next,
                running: job.running,
            })
            .collect(),
        waiting: waiting.into_iter().map(|(run, job)| Review { job, run }).collect(),
        notices,
    })
}

/// The office's files on this box, by name, with their sizes. They are beside
/// the folder of results.
pub fn files(door: &Asks) -> Result<Vec<Named>, String> {
    let (_, results) = jobs(door)?;
    let folder = results.parent().ok_or("the box has no place for files")?.join("files");
    let mut all: Vec<Named> = names(&folder)
        .into_iter()
        // one that begins with a dot is on its way here
        .filter(|name| !name.starts_with('.'))
        .filter_map(|name| {
            let about = fs::symlink_metadata(folder.join(&name)).ok()?;
            about.is_file().then_some(Named {
                name,
                bytes: about.len(),
            })
        })
        .collect();
    all.sort_by(|one, other| one.name.cmp(&other.name));
    Ok(all)
}

/// What is in a folder, by name; nothing if it cannot be read.
pub fn names(folder: &Path) -> Vec<String> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect()
}

/// The runs that left something in `side`, a folder with one for each job and
/// in it one for each run: the latest `most`, latest first.
pub fn runs(side: &Path, most: usize) -> Vec<(u64, String)> {
    let mut runs: Vec<(u64, String)> = Vec::new();
    for job in names(side) {
        let of_job = names(&side.join(&job)).into_iter().filter_map(|run| run.parse().ok());
        runs.extend(of_job.map(|run| (run, job.clone())));
    }
    runs.sort_by(|one, other| other.cmp(one));
    runs.truncate(most);
    runs
}

/// Whether less than a twentieth of a disk's room is left.
pub fn nearly_full(free: u64, whole: u64) -> bool {
    free < whole / 20
}

/// The bytes a program that is not root may still write to the file system
/// `folder` is on, and how many it has in all.
///
/// The same as `room` in `crates/pipeosd/src/notices.rs`, on purpose: the crate the
/// two programs share (`door`) calls nothing of the system's.
#[allow(unsafe_code)]
pub fn room(folder: &Path) -> Option<(u64, u64)> {
    let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: the structure is numbers alone, so all zeros is one of it
    let mut found: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path ends in a zero byte, and `found` is ours to write
    if unsafe { libc::statvfs(path.as_ptr(), &raw mut found) } != 0 {
        return None;
    }
    let bytes = |blocks: u64| blocks.saturating_mul(found.f_frsize);
    Some((bytes(found.f_bavail), bytes(found.f_blocks)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_person_is_a_name_and_the_box_the_account_was_made_on() {
        let account = |name: &str, from: Option<&str>| Account {
            name: name.into(),
            role: Role::Viewer,
            change: 1,
            from: from.map(Into::into),
            copied_to: Vec::new(),
        };
        let made = person(&account("Sam", None), "desk");
        assert!(same_person(&made, &person(&account("sam", Some("desk")), "back")));
        assert!(!same_person(&made, &person(&account("Sam", None), "back")));
        assert!(!same_person(&made, &person(&account("Ben", Some("desk")), "back")));
    }

    #[test]
    fn a_disk_is_nearly_full_below_a_twentieth() {
        assert!(nearly_full(0, 100));
        assert!(nearly_full(4, 100));
        assert!(!nearly_full(5, 100));
    }
}
