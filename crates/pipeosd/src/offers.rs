//! Which versions this box may be offered: the newest signed version list it
//! has accepted, and never an older one (#456).
//!
//! A bad release is withdrawn by taking it off the list. An older list still
//! names it and is still well signed, so the box remembers the highest
//! number it has accepted and refuses a lower one for good. That number is
//! kept beside the saved state and is not a part of it: going back to an
//! earlier version must not take it back too.
//!
//! There are two lists (#381): the ordinary one, and the lab's, which also
//! names versions that are still being tried. Each is signed as what it is,
//! so that a box takes no other than its own whoever hands it over, and each
//! has a number of its own. A box is the lab's only if somebody made it one.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use release::Version;
use release::list::{Day, VersionList};
use release::signature::{Keys, Purpose, SignatureFile, measure};
use release::words::Words;
use serde::{Deserialize, Serialize};

use crate::clock;

/// The list of this kind that was accepted, in the state directory.
fn kept_as(lab: bool) -> &'static str {
    if lab { "lab-version-list" } else { "version-list" }
}

/// The words of the version that was last offered, as they were fetched.
const WORDS: &str = "release-words";

/// There on a box of the lab's, beside the lists and not in the saved state:
/// no backup and no going back makes a box one.
const LAB: &str = "lab-box";

/// Whether this box is one of the lab's.
pub fn is_lab(state_dir: &Path) -> bool {
    state_dir.join(LAB).exists()
}

/// Makes this box one of the lab's, or an ordinary one again.
pub fn set_lab(state_dir: &Path, lab: bool) -> Result<(), String> {
    let file = state_dir.join(LAB);
    let done = if lab {
        fs::create_dir_all(state_dir).and_then(|()| File::create(&file)?.sync_all())
    } else {
        match fs::remove_file(&file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        }
    };
    done.and_then(|()| File::open(state_dir)?.sync_all())
        .map_err(|e| format!("which list this box reads could not be saved: {e}"))
}

/// The list this box has accepted. The number and the day are beside the
/// list and not only in it, so that a version that cannot read a later
/// list's format still knows them.
#[derive(Serialize, Deserialize)]
struct Kept {
    number: u64,
    signed: String,
    list: String,
}

/// What the box knows about versions newer than its own.
#[derive(Debug, PartialEq, Eq)]
pub struct Offer {
    /// The newest version it may be offered, if there is one newer than
    /// the one that runs.
    pub newer: Option<Version>,
    /// The length of that version's image and its SHA-512, as the list
    /// gives them.
    pub image: Option<(u64, String)>,
    /// The day the list was signed, if there is a list.
    pub signed: Option<Day>,
    /// Why nothing can be said: there is no list, or it is out of date.
    pub problem: Option<String>,
    /// What is new in `newer`, if the box has its words.
    pub changes: Vec<String>,
}

/// Takes a list, if both release keys signed it and it is not older than
/// the one this box has.
pub fn accept(state_dir: &Path, keys: &Keys, list: &str, signature: &str) -> Result<(), String> {
    let lab = is_lab(state_dir);
    let purpose = if lab {
        Purpose::LabVersionList
    } else {
        Purpose::VersionList
    };
    // who signed it comes first: nothing in it is read before
    let not_signed = |why: &dyn std::fmt::Display| format!("the version list is not a signed one: {why}");
    let (size, sha512) = measure(list.as_bytes()).map_err(|e| not_signed(&e))?;
    SignatureFile::parse(signature.as_bytes(), purpose)
        .and_then(|signature| signature.check(keys, size, &sha512))
        .map_err(|e| not_signed(&e))?;
    let kept = kept(state_dir, lab);
    let read = VersionList::parse(list.as_bytes()).map_err(|e| e.to_string())?;
    let accepted = kept.as_ref().map_or(0, |kept| kept.number);
    read.usable(accepted, today(kept.as_ref())).map_err(|e| e.to_string())?;
    if kept.is_some_and(|kept| kept.number == read.number) {
        return Ok(());
    }
    let kept = Kept {
        number: read.number,
        signed: read.signed.to_string(),
        list: list.into(),
    };
    save(state_dir, lab, &kept).map_err(|e| format!("the version list could not be kept: {e}"))
}

/// Takes the words of the version `running` is offered, if both release keys
/// signed them. They change what is said and nothing that is installed.
pub fn accept_words(
    state_dir: &Path,
    keys: &Keys,
    running: Option<Version>,
    words: &str,
    signature: &str,
) -> Result<(), String> {
    let not_signed = |why: &dyn std::fmt::Display| format!("the words are not signed ones: {why}");
    let (size, sha512) = measure(words.as_bytes()).map_err(|e| not_signed(&e))?;
    SignatureFile::parse(signature.as_bytes(), Purpose::Words)
        .and_then(|signature| signature.check(keys, size, &sha512))
        .map_err(|e| not_signed(&e))?;
    let read = Words::parse(words.as_bytes())?;
    if look(state_dir, running).newer != Some(read.version) {
        return Err("the words are about a version that is not the one offered".into());
    }
    write_whole(state_dir, WORDS, words.as_bytes()).map_err(|e| format!("the words could not be kept: {e}"))
}

/// The lines kept for `version`, or none.
fn words_of(state_dir: &Path, version: Version) -> Vec<String> {
    let kept = fs::read(state_dir.join(WORDS)).ok();
    kept.and_then(|bytes| Words::parse(&bytes).ok())
        .filter(|words| words.version == version)
        .map_or_else(Vec::new, |words| words.changes)
}

/// What `running` may be offered, by the list this box has.
pub fn look(state_dir: &Path, running: Option<Version>) -> Offer {
    let Some(kept) = kept(state_dir, is_lab(state_dir)) else {
        return Offer {
            newer: None,
            image: None,
            signed: None,
            problem: Some("this box has no version list yet".into()),
            changes: Vec::new(),
        };
    };
    let list = VersionList::parse(kept.list.as_bytes()).and_then(|list| {
        list.usable(kept.number, today(Some(&kept)))?;
        Ok(list)
    });
    let signed = Day::parse(&kept.signed);
    match list {
        Ok(list) => {
            let newest = running.and_then(|running| list.newer_than(running).last());
            Offer {
                newer: newest.map(|entry| entry.version),
                image: newest.map(|entry| (entry.size, entry.sha512.clone())),
                signed,
                problem: None,
                changes: newest.map_or_else(Vec::new, |entry| words_of(state_dir, entry.version)),
            }
        }
        Err(why) => Offer {
            newer: None,
            image: None,
            signed,
            problem: Some(why.to_string()),
            changes: Vec::new(),
        },
    }
}

/// The day the newest list this box has accepted was signed: the clock
/// cannot be right if it says an earlier one.
pub fn signed(state_dir: &Path) -> Option<Day> {
    let day = |lab| Day::parse(&kept(state_dir, lab)?.signed);
    day(false).max(day(true))
}

/// The day a list is judged by. A clock can be behind, and then it is the
/// latest day that is known to have been (Sam, 2026-12-12): the day this
/// version was made, or the day the list it has was signed.
fn today(kept: Option<&Kept>) -> Day {
    let known = kept.and_then(|kept| Day::parse(&kept.signed));
    let clock = Day::from_clock(clock::now().max(clock::built()));
    known.map_or(clock, |known| known.max(clock))
}

fn file(state_dir: &Path, lab: bool) -> PathBuf {
    state_dir.join(kept_as(lab))
}

fn kept(state_dir: &Path, lab: bool) -> Option<Kept> {
    let bytes = match fs::read(file(state_dir, lab)) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return None,
        Err(e) => {
            eprintln!("pipeosd: the version list cannot be read: {e}");
            return None;
        }
    };
    serde_json::from_slice(&bytes)
        .inspect_err(|e| eprintln!("pipeosd: the version list that was kept is damaged: {e}"))
        .ok()
}

fn save(state_dir: &Path, lab: bool, kept: &Kept) -> io::Result<()> {
    write_whole(state_dir, kept_as(lab), &serde_json::to_vec(kept)?)
}

/// Whole or not at all, whenever the power goes.
fn write_whole(state_dir: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(state_dir)?;
    let beside = state_dir.join(name).with_extension("new");
    let mut new = File::create(&beside)?;
    new.write_all(bytes)?;
    new.sync_all()?;
    fs::rename(&beside, state_dir.join(name))?;
    File::open(state_dir)?.sync_all()
}
