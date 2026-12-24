//! What other boxes were given, and which of them an Owner here took out
//! (`docs/cluster.md` section 8): names of accounts and of keys, never a
//! password and never a key.
//!
//! A box that was taken out may still hold what it was given. This box
//! writes down what it gave each other box, and what it hears that others
//! gave one that was taken out, so that it can still say so when they are
//! gone too.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Mutex, PoisonError};

use door::{Request, Response, TakenOut};
use serde::{Deserialize, Serialize};

use crate::clock;
use crate::state::{GIVEN, State};

/// The most names kept for one box: a box has a hundred accounts at most.
const MOST: usize = 200;

/// The most boxes anything is kept for.
const BOXES: usize = 256;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    /// By the id of the box they were given to.
    given: BTreeMap<String, Had>,
    /// The boxes that were taken out and that no Owner is done with.
    out: BTreeMap<String, Out>,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Had {
    accounts: BTreeSet<String>,
    keys: BTreeSet<String>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Out {
    name: String,
    at: u64,
}

/// One change at a time: each reads all of it and writes all of it.
static CHANGING: Mutex<()> = Mutex::new(());

fn read(state: &State) -> Result<Saved, String> {
    match state.read(&GIVEN).map_err(|e| e.to_string())? {
        None => Ok(Saved::default()),
        Some(content) => {
            serde_json::from_value(content).map_err(|_| "the saved list of what boxes were given is damaged".into())
        }
    }
}

fn change<T>(state: &State, change: impl FnOnce(&mut Saved) -> Result<T, String>) -> Result<T, String> {
    let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
    let mut saved = read(state)?;
    let done = change(&mut saved)?;
    let content = serde_json::to_value(&saved).map_err(|e| e.to_string())?;
    state.write(&GIVEN, content).map_err(|e| e.to_string())?;
    Ok(done)
}

/// A name that can be an account's: another box may be the one that says it.
fn is_a_name(name: &str) -> bool {
    !name.is_empty() && name.len() <= 256 && !name.chars().any(char::is_control)
}

fn is_a_key(name: &str) -> bool {
    name == door::PIPE_CLUSTER_SHARED_AS || door::KEYS.iter().any(|(key, _)| *key == name)
}

/// Writes down that the box `to` was given these.
pub fn add(state: &State, to: &str, accounts: &[String], keys: &[String]) -> Result<(), String> {
    change(state, |saved| {
        if !saved.given.contains_key(to) && saved.given.len() >= BOXES {
            return Err("too many boxes were given something".into());
        }
        let had = saved.given.entry(to.into()).or_default();
        for name in accounts.iter().filter(|name| is_a_name(name)) {
            if had.accounts.len() < MOST {
                had.accounts.insert(name.clone());
            }
        }
        had.keys.extend(keys.iter().filter(|key| is_a_key(key)).cloned());
        Ok(())
    })
}

/// An Owner took this box out: it is listed until one says that they are done.
fn note(state: &State, id: &str, name: &str) -> Result<(), String> {
    change(state, |saved| {
        let out = Out {
            name: name.into(),
            at: clock::now(),
        };
        saved.out.insert(id.into(), out);
        Ok(())
    })
}

/// The boxes that were taken out, with what each was given.
fn taken_out(state: &State) -> Result<Response, String> {
    let saved = read(state)?;
    let mut boxes: Vec<TakenOut> = saved
        .out
        .iter()
        .map(|(id, out)| {
            let had = saved.given.get(id);
            TakenOut {
                id: id.clone(),
                name: out.name.clone(),
                at: out.at,
                accounts: had.map_or_else(Vec::new, |had| had.accounts.iter().cloned().collect()),
                keys: had.map_or_else(Vec::new, |had| had.keys.iter().cloned().collect()),
            }
        })
        .collect();
    boxes.sort_by_key(|one| one.at);
    Ok(Response::TakenOut { boxes })
}

/// Carries out a request that is about what boxes were given.
pub fn answer(request: &Request, state: &State) -> Result<Response, String> {
    match request {
        Request::Given { to, accounts, keys } => {
            if !accounts.is_empty() || !keys.is_empty() {
                add(state, to, accounts, keys)?;
            }
            let mut saved = read(state)?;
            let had = saved.given.remove(to).unwrap_or_default();
            Ok(Response::Given {
                accounts: had.accounts.into_iter().collect(),
                keys: had.keys.into_iter().collect(),
            })
        }
        Request::NoteTakenOut { id, name } => {
            note(state, id, name)?;
            taken_out(state)
        }
        Request::TakenOut {} => taken_out(state),
        Request::TakenOutDone { id } => {
            change(state, |saved| {
                saved.out.remove(id);
                Ok(())
            })?;
            taken_out(state)
        }
        _ => Err("that is not a request about what boxes were given".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_box_was_given_is_listed_from_when_it_is_taken_out_until_done() {
        let dir = std::env::temp_dir().join(format!("given-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let state = State::at(&dir);
        let listed = || match answer(&Request::TakenOut {}, &state).unwrap() {
            Response::TakenOut { boxes } => boxes,
            other => panic!("{other:?}"),
        };
        add(&state, "two", &["Ben".into()], &["GH_TOKEN".into()]).unwrap();
        add(&state, "two", &["Ben".into(), "a\nline".into()], &["sk-a-value".into()]).unwrap();
        assert!(listed().is_empty(), "it was not taken out");
        note(&state, "two", "box-2").unwrap();
        let one = listed().remove(0);
        assert_eq!((one.accounts, one.keys), (vec!["Ben".into()], vec!["GH_TOKEN".into()]));
        answer(&Request::TakenOutDone { id: "two".into() }, &state).unwrap();
        assert!(listed().is_empty());
    }
}
