//! What people ask for a job to do, and what an Owner answered (#389).
//!
//! It is words and nothing else: nothing here is run, and no job reads it.
//! That is why it is not kept with what a team is asked (`team.rs`), where
//! the coordinator's job takes up every line, and which only a box in a team
//! has. It is one file beside the results, root's, which a backup carries
//! with them.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::{Mutex, PoisonError};

use door::{JobAnswer, JobRequest};

use crate::results;

/// The longest name, what it should do, and answer, in characters.
const LONGEST_NAME: usize = 60;
const LONGEST_WORDS: usize = 2000;
const LONGEST_ANSWER: usize = 200;

/// How many are kept.
const MOST: usize = 50;

/// How large they may be together, written down. All of them have to fit in
/// one answer through the door, with room for the answers still to be given.
const MOST_BYTES: usize = door::MAX_FRAME * 2 / 3;

/// Held while the file is read and written again.
static ONE: Mutex<()> = Mutex::new(());

/// All of them, the oldest first.
pub fn all(data: &Path) -> Result<Vec<JobRequest>, String> {
    let failed = |e: String| format!("the requests cannot be read: {e}");
    match fs::read(results::folder(data).join("requests")) {
        Ok(text) => serde_json::from_slice(&text).map_err(|e| failed(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(e) => Err(failed(e.to_string())),
    }
}

fn keep(data: &Path, requests: &[JobRequest]) -> Result<(), String> {
    let folder = results::folder(data);
    let write = || -> io::Result<()> {
        let beside = folder.join(".requests");
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&beside)?;
        file.write_all(&serde_json::to_vec(requests)?)?;
        file.sync_all()?;
        fs::rename(&beside, folder.join("requests"))?;
        fs::File::open(&folder)?.sync_all()
    };
    write().map_err(|e| format!("the request was not kept: {e}"))
}

/// What a person typed, without what no page shows.
fn typed(text: &str, longest: usize, what: &str) -> Result<String, String> {
    let text: String = text.chars().filter(|c| !c.is_control() || *c == '\n').collect();
    let text = text.trim();
    if text.is_empty() || text.chars().count() > longest {
        return Err(format!("{what} is 1 to {longest} characters"));
    }
    Ok(text.into())
}

/// Keeps what a person asks for.
pub fn ask(data: &Path, name: &str, words: &str, by: &str, now: u64) -> Result<(), String> {
    let name = typed(&name.replace('\n', " "), LONGEST_NAME, "the name of a request")?;
    let words = typed(words, LONGEST_WORDS, "what a request should do")?;
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut requests = all(data)?;
    requests.push(JobRequest {
        id: requests.iter().map(|one| one.id).max().unwrap_or(0) + 1,
        at: now,
        by: by.into(),
        name,
        words,
        answer: None,
        left: false,
    });
    // room is made by the oldest that has its answer: none that waits is lost
    while requests.len() > MOST || serde_json::to_vec(&requests).map_err(|e| e.to_string())?.len() > MOST_BYTES {
        let Some(old) = requests.iter().position(|one| one.answer.is_some()) else {
            return Err("too many requests wait for an answer: ask an Owner to answer some".into());
        };
        requests.remove(old);
    }
    keep(data, &requests)
}

/// Parts the requests made under a name from whoever has that name next. It
/// is called before an account is made, so it holds however the earlier one
/// went: removed here or by another box, or not brought back with a backup.
pub fn part_from(data: &Path, name: &str) -> Result<(), String> {
    let name = name.trim().to_lowercase();
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut requests = all(data)?;
    let mut found = false;
    for one in &mut requests {
        if !one.left && one.by.to_lowercase() == name {
            (one.left, found) = (true, true);
        }
    }
    if found { keep(data, &requests) } else { Ok(()) }
}

/// An Owner's yes or no to one, given once.
pub fn answer(data: &Path, id: u64, yes: bool, words: &str, by: &str, now: u64) -> Result<(), String> {
    let words = match words.trim() {
        "" => String::new(),
        words => typed(&words.replace('\n', " "), LONGEST_ANSWER, "what is said with an answer")?,
    };
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let mut requests = all(data)?;
    let Some(one) = requests.iter_mut().find(|one| one.id == id) else {
        return Err("there is no such request".into());
    };
    if one.answer.is_some() {
        return Err("that request is answered already".into());
    }
    one.answer = Some(JobAnswer {
        yes,
        words,
        by: by.into(),
        at: now,
    });
    keep(data, &requests)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_counts_characters_and_all_that_is_kept_fits_through_the_door() {
        let data = std::env::temp_dir().join(format!("pipeos-job-requests-long-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(results::folder(&data)).unwrap();
        let (name, words) = ("ä".repeat(LONGEST_NAME), "語".repeat(LONGEST_WORDS));
        assert!(ask(&data, &format!("{name}ä"), "words", "Ben", 1).is_err());
        let mut kept = 0;
        while ask(&data, &name, &words, "Ben", 1).is_ok() {
            kept += 1;
        }
        assert!(kept > 0 && kept < MOST);
        assert!(serde_json::to_vec(&all(&data).unwrap()).unwrap().len() <= MOST_BYTES);
        // a new person of that name is parted from every one of them
        part_from(&data, "BEN").unwrap();
        assert!(all(&data).unwrap().iter().all(|one| one.left));
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn what_waits_for_an_answer_is_never_dropped_to_make_room() {
        let data = std::env::temp_dir().join(format!("pipeos-job-requests-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(results::folder(&data)).unwrap();
        for _ in 0..MOST {
            ask(&data, "hours", "add them up", "Ben", 1).unwrap();
        }
        assert!(ask(&data, "one more", "words", "Ben", 2).is_err());
        answer(&data, 2, false, "not now", "Sam", 3).unwrap();
        ask(&data, "one more", "words", "Ben", 4).unwrap();
        let kept = all(&data).unwrap();
        assert_eq!(kept.len(), MOST);
        assert!(kept.iter().all(|one| one.answer.is_none() && one.id != 2));
        fs::remove_dir_all(&data).unwrap();
    }
}
