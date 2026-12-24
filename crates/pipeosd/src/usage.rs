//! What the assistant has cost (#387): one line for each call of it, kept in
//! the working set, and the figures made of them. It only shows: nothing is
//! capped or stopped.
//!
//! A role's script leaves its lines among its job's own files
//! (`roles/common.sh`), since it may write nowhere else. A job is not
//! trusted: only numbers and a short name are taken from a line, and only so
//! many lines. Which job and which role is what the box knows, not what a
//! line says. The price is the one the assistant gave, as its job passed it
//! on. Nothing of what was asked or answered is in a line.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use door::{JobUsed, Response, Used};
use serde::{Deserialize, Serialize};

use crate::working::Working;
use crate::{clock, jobs, when};

/// What a job's script leaves its lines in, among the job's files.
const LEFT: &str = ".assistant-usage";

/// The most that is read of it, and the most lines taken, at one time.
const MOST_BYTES: u64 = 64 * 1024;
const MOST_LINES: usize = 500;

/// The most calls of one job that are kept for one day.
const MOST_A_DAY: usize = 500;

/// How long a line is kept: longer than any month.
const KEPT: u64 = 62 * 86_400;

/// The most one call can say it used, and cost.
const MOST_TOKENS: u64 = 1_000_000_000;
const MOST_PRICE: u64 = 10_000 * 1_000_000;

/// One call of the assistant.
#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Call {
    at: u64,
    job: String,
    role: String,
    model: String,
    tokens_in: u64,
    tokens_out: u64,
    /// In millionths of a US dollar; none when the assistant gave none.
    price: Option<u64>,
}

/// One at a time: lines are not to be taken twice.
static ONE: Mutex<()> = Mutex::new(());

/// Takes in what every role's job has left. One job's that cannot be read
/// does not keep the others' from being taken.
pub fn take_in(data: &Path, working: &Working) -> Result<(), String> {
    let failed: Vec<String> = jobs::names(data)?
        .iter()
        .filter_map(|name| take_in_job(data, name, working).err())
        .collect();
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("; "))
    }
}

/// Takes in what one job has left, if it is a role's.
pub fn take_in_job(data: &Path, job: &str, working: &Working) -> Result<(), String> {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(role) = jobs::role_of(data, job).flatten() else {
        return Ok(());
    };
    let files = data.join("jobs").join(job).join("files");
    let left = take(&files).map_err(|e| format!("what the job {job} used of the assistant was not read: {e}"))?;
    let now = clock::now();
    let new: Vec<Call> = left
        .lines()
        .filter_map(|line| call(line, job, &role, now))
        .take(MOST_LINES)
        .collect();
    if new.is_empty() {
        return Ok(());
    }
    working.keep_usage(&with(&working.usage(), new, now))
}

/// The lines a job left, which are then gone. The folder is the job's: what
/// is there may be anything, and no link is followed and nothing waited for.
fn take(files: &Path) -> io::Result<String> {
    let taken = files.join(format!("{LEFT}.taken"));
    match fs::rename(files.join(LEFT), &taken) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(String::new()),
        done => done?,
    }
    let read = || {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(&taken)?;
        let mut bytes = Vec::new();
        if file.metadata()?.is_file() {
            file.take(MOST_BYTES).read_to_end(&mut bytes)?;
        }
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    };
    let text = read();
    // first gone and then counted: never twice
    fs::remove_file(&taken)?;
    text
}

/// A line a job left, if it is one: `WHEN MODEL IN OUT PRICE`.
fn call(line: &str, job: &str, role: &str, now: u64) -> Option<Call> {
    let number = |word: &str, most: u64| word.parse::<u64>().ok().filter(|n| *n <= most);
    let words: Vec<&str> = line.split(' ').collect();
    let [at, model, tokens_in, tokens_out, price] = words[..] else {
        return None;
    };
    let short = (1..=64).contains(&model.len())
        && model
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._:-[]".contains(&b));
    if !short {
        return None;
    }
    Some(Call {
        // not later than it is read
        at: number(at, u64::MAX)?.min(now),
        job: job.into(),
        role: role.into(),
        model: model.into(),
        tokens_in: number(tokens_in, MOST_TOKENS)?,
        tokens_out: number(tokens_out, MOST_TOKENS)?,
        price: match price {
            "-" => None,
            price => Some(number(price, MOST_PRICE)?),
        },
    })
}

/// The lines kept, with the new ones: without the old, and without what is
/// more than a job may have for one day.
fn with(kept: &str, new: Vec<Call>, now: u64) -> String {
    let mut a_day: BTreeMap<(String, u64), usize> = BTreeMap::new();
    kept.lines()
        .filter_map(|line| serde_json::from_str::<Call>(line).ok())
        .chain(new)
        .filter(|call| call.at + KEPT >= now)
        .filter(|call| {
            let many = a_day.entry((call.job.clone(), call.at / 86_400)).or_default();
            *many += 1;
            *many <= MOST_A_DAY
        })
        .filter_map(|call| serde_json::to_string(&call).ok())
        .map(|line| line + "\n")
        .collect()
}

/// The figures of today, of this month and of each job in it: for the page
/// and for the command, which so cannot differ.
pub fn figures(working: &Working, assistant: bool, zone: Option<&str>, now: u64) -> Response {
    let found = zone.and_then(|name| Some((name, when::Zone::named(name, Path::new(when::ZONES)).ok()?)));
    // the date there, such as 2026-12-24
    let date = |at: u64| match &found {
        Some((_, zone)) => zone.says(at).split(' ').nth(1).unwrap_or_default().to_string(),
        None => release::list::Day::from_clock(at).to_string(),
    };
    let today_is = date(now);
    let month_of = |date: &str| date.rsplit_once('-').map(|(month, _)| month.to_string());
    let (mut today, mut month) = (Used::default(), Used::default());
    let mut jobs: BTreeMap<(String, String), Used> = BTreeMap::new();
    for line in working.usage().lines() {
        let Ok(call) = serde_json::from_str::<Call>(line) else {
            continue;
        };
        let on = date(call.at);
        if month_of(&on) != month_of(&today_is) {
            continue;
        }
        if on == today_is {
            add(&mut today, &call);
        }
        add(&mut month, &call);
        add(jobs.entry((call.job.clone(), call.role.clone())).or_default(), &call);
    }
    Response::Usage {
        assistant,
        zone: found.as_ref().map_or("UTC", |(name, _)| name).to_string(),
        today,
        month,
        jobs: jobs
            .into_iter()
            .map(|((job, role), month)| JobUsed { job, role, month })
            .collect(),
    }
}

fn add(used: &mut Used, call: &Call) {
    used.calls += 1;
    used.tokens_in = used.tokens_in.saturating_add(call.tokens_in);
    used.tokens_out = used.tokens_out.saturating_add(call.tokens_out);
    match call.price {
        Some(price) => used.price = used.price.saturating_add(price),
        None => used.without_price += 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_numbers_and_a_short_name_are_taken_from_what_a_job_left() {
        let read = |line: &str| call(line, "team", "builder", 100);
        let good = read("999 claude-opus-5-6 10 20 -").unwrap();
        assert_eq!((good.at, good.tokens_in, good.price), (100, 10, None));
        for line in [
            "1 claude 10 20",
            "1 claude 10 20 5 more",
            "1 what-was-asked? 10 20 5",
            "1 claude -10 20 5",
            "1 claude 10 20 99999999999999",
            "now claude 10 20 5",
        ] {
            assert_eq!(read(line), None, "{line}");
        }
    }

    #[test]
    fn a_job_has_so_many_lines_a_day_and_a_link_it_left_is_not_followed() {
        let many = (0..MOST_A_DAY + 1).filter_map(|_| call("100 m 1 1 1", "team", "builder", 100));
        assert_eq!(with("", many.collect(), 100).lines().count(), MOST_A_DAY);

        let dir = std::env::temp_dir().join(format!("usage-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("secret"), "1 m 1 1 1\n").unwrap();
        std::os::unix::fs::symlink(dir.join("secret"), dir.join(LEFT)).unwrap();
        assert!(take(&dir).is_err());
        assert!(dir.join("secret").exists() && !dir.join(LEFT).exists());
        fs::remove_dir_all(dir).unwrap();
    }
}
