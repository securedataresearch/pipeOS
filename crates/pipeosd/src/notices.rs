//! The list of what happened (#394): kept on the box, so that what went
//! wrong at night and was well again an hour later is still there to read in
//! the morning. It is written when a thing is first seen, whether or not
//! anybody has a page open.
//!
//! An entry holds names and times alone. Why a job did not work is not copied
//! into it: that is read from the job's history each time it is asked for.
//! So no key, password or recovery code can get into the file.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::CString;
use std::fs::{self, File};
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use door::{Notice, Noticed, Verdict};
use serde::{Deserialize, Serialize};

use crate::{Settings, backup, boot, clock, health, jobs, places};

/// The most entries the list has. The oldest that are over go first.
const MOST: usize = 100;

/// The most things one daily summary names.
const MOST_SUMMED: usize = 20;

/// A day's summary is made at the first look after this hour, UTC.
const SUMMARY_HOUR: u64 = 5;

/// How often the box looks, and at how many looks it also checks its health.
const EVERY: Duration = Duration::from_secs(60);
const HEALTH_EVERY: u32 = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
struct Entry {
    id: u64,
    at: u64,
    over: Option<u64>,
    what: Noticed,
    /// For a job that did not work: when the first run that did not started.
    #[serde(default)]
    run: Option<u64>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct List {
    /// The number of the last entry.
    last: u64,
    /// The oldest first.
    entries: Vec<Entry>,
    /// For each job, the last run of its history that was looked at: when it
    /// started and how long it took.
    ran: BTreeMap<String, (u64, u64)>,
    /// The day the last summary was looked into.
    summed: u64,
    /// For each person, the highest number they have seen.
    seen: BTreeMap<String, u64>,
}

impl List {
    fn add(&mut self, what: Noticed, at: u64, over: Option<u64>, run: Option<u64>) {
        self.last += 1;
        self.entries.push(Entry {
            id: self.last,
            at,
            over,
            what,
            run,
        });
        while self.entries.len() > MOST {
            // what is still going on stays
            let Some(old) = self.entries.iter().position(|one| one.over.is_some()) else {
                break;
            };
            self.entries.remove(old);
        }
    }

    fn going(&self, what: &Noticed) -> bool {
        self.entries.iter().any(|one| one.over.is_none() && one.what == *what)
    }

    /// Of the things `of` picks, `holding` are so at this moment: each that
    /// is new gets an entry, and each that no longer is, is over.
    fn settle(&mut self, of: impl Fn(&Noticed) -> bool, holding: &[Noticed], now: u64) {
        for one in &mut self.entries {
            if one.over.is_none() && of(&one.what) && !holding.contains(&one.what) {
                one.over = Some(now);
            }
        }
        for what in holding {
            if !self.going(what) {
                self.add(what.clone(), now, None, None);
            }
        }
    }

    /// Takes in the runs of a job's history, the oldest first, that were not
    /// looked at before.
    fn runs(&mut self, job: &str, history: &[jobs::Ended]) {
        let mark = self.ran.get(job).copied();
        let after = mark.and_then(|mark| history.iter().rposition(|run| (run.started, run.seconds) == mark));
        let new: Vec<&jobs::Ended> = match (after, mark) {
            (Some(at), _) => history[at + 1..].iter().collect(),
            // the history lost its end in a power cut, or its older half
            (None, Some((started, _))) => history.iter().filter(|run| run.started > started).collect(),
            (None, None) => history.iter().collect(),
        };
        let what = Noticed::JobFailed { job: job.into() };
        for run in new {
            let ended = run.started.saturating_add(run.seconds);
            if run.problem.is_none() {
                self.settle(|one| *one == what, &[], ended);
            } else if !self.going(&what) {
                self.add(what.clone(), ended, None, Some(run.started));
            }
            self.ran.insert(job.into(), (run.started, run.seconds));
        }
    }

    /// Once a day, one entry that names what still needs attention, and none
    /// on a day when nothing does.
    fn sum_up(&mut self, now: u64) {
        let day = now.saturating_sub(SUMMARY_HOUR * 3600) / 86400;
        if day == self.summed {
            return;
        }
        self.summed = day;
        let open = self.entries.iter().filter(|one| one.over.is_none());
        let mut items: Vec<Noticed> = open.map(|one| one.what.clone()).collect();
        if items.is_empty() {
            return;
        }
        let more = items.len().saturating_sub(MOST_SUMMED);
        items.truncate(MOST_SUMMED);
        self.add(Noticed::Summary { items, more }, now, Some(now), None);
    }
}

/// The list in memory, and what of it is on the stick. It stays in memory
/// when the disk takes nothing: a full disk is one of the things it tells of.
#[derive(Debug, Default)]
struct Held {
    list: Option<List>,
    written: String,
}

/// The box's one list, and whether a health verdict since the last look was
/// a fail. That is only marked when it is given: the verdict must not wait
/// for a stick that hangs, which is one of the things it tells of.
#[derive(Debug, Default)]
pub struct Notices(Mutex<Held>, AtomicBool);

impl Notices {
    fn held(&self) -> MutexGuard<'_, Held> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn file(settings: &Settings) -> PathBuf {
    settings.state_dir.join("notices")
}

/// Changes the list and writes it, if it changed. Nothing is done while the
/// data volume is not there: an empty list must not take the place of the
/// one on it.
fn change<T>(settings: &Settings, change: impl FnOnce(&mut List) -> T) -> Result<T, String> {
    health::data_volume_is_mounted(&places(settings))?;
    let mut held = settings.notices.held();
    let Held { list, written } = &mut *held;
    let list = list.get_or_insert_with(|| {
        let text = fs::read_to_string(file(settings)).unwrap_or_default();
        let read = serde_json::from_str(&text);
        if !text.is_empty() {
            written.clone_from(&text);
        }
        read.unwrap_or_else(|e| {
            if !text.is_empty() {
                eprintln!("pipeosd: the list of notices cannot be read, and begins again: {e}");
            }
            List::default()
        })
    });
    let done = change(list);
    let text = serde_json::to_string(list).map_err(|e| e.to_string())?;
    if text != *written {
        match write(&file(settings), &text) {
            Ok(()) => *written = text,
            Err(e) => eprintln!("pipeosd: the list of notices was not written, and is tried again: {e}"),
        }
    }
    Ok(done)
}

fn write(file: &Path, text: &str) -> std::io::Result<()> {
    let beside = file.with_extension("new");
    let mut to = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&beside)?;
    to.write_all(text.as_bytes())?;
    to.sync_all()?;
    fs::rename(&beside, file)?;
    File::open(file.parent().unwrap_or(Path::new(".")))?.sync_all()
}

/// Looks at everything the box can see of itself, and writes down what is
/// new and what is over.
fn take_stock(settings: &Settings, list: &mut List) {
    let data = &settings.data_volume;
    let now = clock::now();
    match jobs::list(data, &settings.working) {
        Ok(all) => {
            for job in &all {
                list.runs(&job.name, &jobs::history(&settings.working, &job.name));
            }
            let names: BTreeSet<&str> = all.iter().map(|job| job.name.as_str()).collect();
            list.ran.retain(|job, _| names.contains(job.as_str()));
            // a job that was removed has nothing going on
            for one in &mut list.entries {
                if let Noticed::JobFailed { job } = &one.what
                    && one.over.is_none()
                    && !names.contains(job.as_str())
                {
                    one.over = Some(now);
                }
            }
            let waits: Vec<Noticed> = all
                .iter()
                .filter(|job| !job.waits.is_empty())
                .map(|job| Noticed::KeyWaits { job: job.name.clone() })
                .collect();
            list.settle(|one| matches!(one, Noticed::KeyWaits { .. }), &waits, now);
        }
        Err(why) => eprintln!("pipeosd: notices: {why}"),
    }
    let mut holding = Vec::new();
    if room(data).is_some_and(|(free, whole)| free < whole / 20) {
        holding.push(Noticed::DiskFull {});
    }
    if let Some(last) = boot::read_tried(&boot::tried_path(data)).pop()
        && !last.kept
    {
        holding.push(Noticed::Rejected { version: last.version });
    }
    if backup::last(data).is_some_and(|last| last.problem.is_some()) {
        holding.push(Noticed::BackupFailed {});
    }
    if clock::look(&settings.state_dir).wrong.is_some() {
        holding.push(Noticed::ClockWrong {});
    }
    let of = |one: &Noticed| {
        matches!(
            one,
            Noticed::DiskFull {} | Noticed::Rejected { .. } | Noticed::BackupFailed {} | Noticed::ClockWrong {}
        )
    };
    list.settle(of, &holding, now);
    list.sum_up(now);
}

/// The bytes that may still be written to the file system `folder` is on by
/// a program that is not root, and how many it has in all.
///
/// The same as `room` in `crates/pipeos/src/work.rs`, on purpose: the crate the
/// two programs share (`door`) calls nothing of the system's.
#[allow(unsafe_code)]
fn room(folder: &Path) -> Option<(u64, u64)> {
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

/// Looks now.
pub fn look(settings: &Settings) {
    if let Err(why) = change(settings, |list| take_stock(settings, list)) {
        eprintln!("pipeosd: notices: {why}");
    }
}

/// Has the next look write down that this verdict was a fail.
pub fn heard(settings: &Settings, verdict: &Verdict) {
    if matches!(verdict, Verdict::Fail { .. }) {
        settings.notices.1.store(true, Ordering::Relaxed);
    }
}

/// Writes down whether the box is well.
fn verdict(settings: &Settings, well: bool) {
    let holding: &[Noticed] = if well { &[] } else { &[Noticed::Unwell {}] };
    let noted = change(settings, |list| {
        list.settle(|one| matches!(one, Noticed::Unwell {}), holding, clock::now());
    });
    if let Err(why) = noted {
        eprintln!("pipeosd: notices: {why}");
    }
}

/// Writes down which other boxes are not answering.
pub fn silent(settings: &Settings, names: &[String]) -> Result<(), String> {
    let holding: Vec<Noticed> = names
        .iter()
        .take(MOST_SUMMED)
        .map(|name| Noticed::Silent { name: name.clone() })
        .collect();
    change(settings, |list| {
        list.settle(|one| matches!(one, Noticed::Silent { .. }), &holding, clock::now());
    })
}

/// The list as it is after one more look, the newest first, and what
/// `person` has seen of it. With `upto`, they have now seen as far as that.
pub fn read(settings: &Settings, person: &str, upto: Option<u64>) -> Result<(Vec<Notice>, u64), String> {
    let person = person.to_lowercase();
    let (mut entries, seen) = change(settings, |list| {
        take_stock(settings, list);
        if let Some(upto) = upto {
            let seen = list.seen.entry(person.clone()).or_default();
            *seen = (*seen).max(upto.min(list.last));
        }
        (list.entries.clone(), list.seen.get(&person).copied().unwrap_or(0))
    })?;
    entries.sort_by_key(|one| std::cmp::Reverse((one.at, one.id)));
    let notices = entries
        .into_iter()
        .map(|one| Notice {
            why: why(settings, &one),
            id: one.id,
            at: one.at,
            over: one.over,
            what: one.what,
        })
        .collect();
    Ok((notices, seen))
}

/// Why the last run of those an entry stands for did not work, if the job's
/// history still has it.
fn why(settings: &Settings, entry: &Entry) -> Option<String> {
    let (Noticed::JobFailed { job }, Some(first)) = (&entry.what, entry.run) else {
        return None;
    };
    let history = jobs::history(&settings.working, job);
    let of_it = history.into_iter().rev().find(|run| {
        let until = entry.over.unwrap_or(u64::MAX);
        run.problem.is_some() && run.started >= first && run.started < until
    });
    of_it.and_then(|run| run.problem)
}

/// Looks for as long as the box runs.
pub fn watch(settings: &Settings) {
    let mut looks = 0u32;
    loop {
        look(settings);
        if looks % HEALTH_EVERY == HEALTH_EVERY - 1 {
            let found = health::verdict(health::checks(&places(settings)), settings.health_limit);
            heard(settings, &found);
            if matches!(found, Verdict::Pass {}) {
                verdict(settings, true);
            }
        }
        if settings.notices.1.swap(false, Ordering::Relaxed) {
            verdict(settings, false);
        }
        looks = looks.wrapping_add(1);
        thread::sleep(EVERY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_what_goes_on_as_one_entry_and_drops_the_oldest_that_is_over() {
        let run = |started, problem: Option<&str>| jobs::Ended {
            started,
            seconds: 1,
            problem: problem.map(Into::into),
        };
        let mut list = List::default();
        let history = [run(10, Some("no")), run(20, Some("no")), run(30, None)];
        list.runs("hours", &history[..2]);
        list.runs("hours", &history[..2]);
        assert_eq!(list.entries.len(), 1);
        list.runs("hours", &history);
        assert_eq!((list.entries.len(), list.entries[0].over), (1, Some(31)));

        list.settle(|_| true, &[Noticed::DiskFull {}], 40);
        for day in 1..=MOST as u64 {
            list.sum_up(day * 86400 + SUMMARY_HOUR * 3600);
        }
        assert_eq!(list.entries.len(), MOST);
        assert!(list.going(&Noticed::DiskFull {}), "what goes on is not dropped");
        assert!(!list.entries.iter().any(|one| one.run.is_some()), "the oldest is");
    }
}
