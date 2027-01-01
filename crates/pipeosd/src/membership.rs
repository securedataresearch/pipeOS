//! This box's identity and its copy of the member list (`docs/cluster.md`
//! sections 3 and 4; the rules are in the `cluster` crate).
//!
//! Every record is checked before it is kept: a box's id is worked out from
//! its two keys, so a record that names somebody else's keys is not one.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use cluster::{Authority, HIGHEST, Members, QUIET};
use crypto::password::{hex, unhex};
use crypto::tls::{Identity, KnownBy};
use crypto::{SEED_LEN, SigningKey};
use door::{HeardJobs, Request, Response, Secret, SharedAuthority};
use serde::{Deserialize, Serialize};

use crate::certificates;
use crate::state::{self, CLUSTER, HEARD_JOBS, LEFT, NAME, SEEN, State};

/// The most records a list may have: many times the boxes promised, with
/// those that were removed.
const MOST: usize = 64;

/// How often, at the most, the time a box that answers was heard is written:
/// the stick is not written for each.
const SEEN_EVERY: u64 = 60 * 60;

/// When the others were last heard, as told since `pipeosd` started, for each
/// place state is kept: newer than what is written, while they answer.
static HEARD: Mutex<BTreeMap<PathBuf, BTreeMap<String, u64>>> = Mutex::new(BTreeMap::new());
/// The jobs heard, held in the same way.
static JOBS: Mutex<BTreeMap<PathBuf, BTreeMap<String, HeardJobs>>> = Mutex::new(BTreeMap::new());

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Saved {
    /// A seed for each key, as hexadecimal text.
    ed25519: String,
    ml_dsa_87: String,
    members: Members,
}

/// This box's part in its cluster.
pub struct Cluster(State);

/// One change at a time: each reads all of it and writes all of it.
static CHANGING: Mutex<()> = Mutex::new(());

/// Said about a box that may have been one a moment ago.
const NOT_ANY_MORE: &str = "that box is not in the cluster";
const ONLY_WORKS: &str = "that machine came in by a pass: it is given work, and says nothing of the cluster";

/// Held over everything that is about who is in the cluster and who may have
/// the authority, from the question to the last thing written: so a box gets
/// no authority while it is being removed, and is not claimed while it joins.
pub fn one_at_a_time() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// How long the record of a machine with no disk lasts after it was last
/// renewed, in seconds, and how much of that may be left before a box that
/// hears the machine renews it: so a box writes its list once a minute for
/// such a machine, and the record of one that stopped is gone within three.
const BLANK_LASTS: u64 = 180;
const BLANK_RENEWED_BELOW: u64 = 120;

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

impl Cluster {
    /// Renews the records that end of the machines heard in the last
    /// seconds, and of this one if it is such a machine; then drops those
    /// whose end is past. Nothing is written when nothing changed.
    fn renew_and_drop(&self, seen: &BTreeMap<String, u64>) -> Result<(), String> {
        let now = now();
        let due = |members: &Members, me: &str| -> Vec<String> {
            let heard = |id: &str| id == me || seen.get(id).is_some_and(|at| at + HEARD_WITHIN >= now);
            let ending = members
                .now()
                .into_iter()
                .filter_map(|(id, member)| Some((id, member.ends?)));
            ending
                .filter(|(id, ends)| heard(id) && *ends < now + BLANK_RENEWED_BELOW)
                .map(|(id, _)| id.to_string())
                .collect()
        };
        let ended = |members: &Members| {
            members
                .all()
                .any(|(_, member)| member.ends.is_some_and(|ends| ends < now))
        };
        let saved = self.change(|_, _| Ok(()))?;
        let me = identity(&saved)?.known_by().id();
        if due(&saved.members, &me).is_empty() && !ended(&saved.members) {
            return Ok(());
        }
        self.change(|me, members| {
            for id in due(members, me) {
                members.renew(&id, now + BLANK_LASTS).map_err(|e| e.to_string())?;
            }
            members.drop_ended(now);
            Ok(())
        })?;
        Ok(())
    }
}

/// Writes into the member list that machines with no disk start from this
/// box, or no longer do: the switch set last in a cluster is the one that
/// holds, on every box (#715).
pub fn set_serving(state: State, on: bool) -> Result<(), String> {
    let _one = one_at_a_time();
    Cluster(state).change(|me, members| members.set_serving(me, on).map_err(|e| e.to_string()))?;
    Ok(())
}

/// Writes into the member list that this member is a program on a computer
/// and does none of the cluster's work, once.
pub fn set_no_work(state: State) -> Result<(), String> {
    let _one = one_at_a_time();
    let cluster = Cluster(state);
    let saved = cluster.change(|_, _| Ok(()))?;
    let me = identity(&saved)?.known_by().id();
    if saved.members.get(&me).is_some_and(|member| !member.no_work) {
        cluster.change(|me, members| members.set_no_work(me).map(|_| ()).map_err(|e| e.to_string()))?;
    }
    Ok(())
}

/// Whether the member list names this box as the one that starts them.
pub fn serves_here(state: State) -> Result<bool, String> {
    let _one = one_at_a_time();
    let saved = Cluster(state).change(|_, _| Ok(()))?;
    let me = identity(&saved)?.known_by().id();
    Ok(saved.members.serving() == Some(me.as_str()))
}

/// A machine counts as heard for this long after a box last heard it.
const HEARD_WITHIN: u64 = 30;

/// Carries out a request that is about the cluster.
#[cfg(test)]
pub fn answer(request: &Request, state: State) -> Result<Response, String> {
    answer_with(request, state, None)
}

/// The same; a box added with `works_until` came in by a pass that ends
/// then (#746).
pub fn answer_with(request: &Request, state: State, works_until: Option<u64>) -> Result<Response, String> {
    let _one = one_at_a_time();
    let cluster = Cluster(state);
    match request {
        Request::Identity {} => {
            let saved = cluster.change(|_, _| Ok(()))?;
            return Ok(Response::Identity {
                ed25519: Secret::new(saved.ed25519),
                ml_dsa_87: Secret::new(saved.ml_dsa_87),
            });
        }
        Request::SharedAuthority { to } => {
            if cluster.change(|_, _| Ok(()))?.members.get(to).is_none() {
                return Err(NOT_ANY_MORE.into());
            }
            let authority = certificates::shared(&cluster.0)?;
            return Ok(Response::SharedAuthority { authority });
        }
        Request::AddMember {
            name, keys, no_disk, ..
        } => {
            let id = id_of(keys).ok_or("those are not a box's keys")?;
            state::check_name(name)?;
            cluster.change(|_, members| {
                members.drop_ended(now());
                if members.all().count() >= MOST && !members.was_removed(&id) {
                    return Err("the list of boxes is full".into());
                }
                let added = if let Some(until) = works_until {
                    members.add_by_pass(&id, name, keys.clone(), now() + BLANK_LASTS, until)
                } else if *no_disk {
                    members.add_until(&id, name, keys.clone(), now() + BLANK_LASTS)
                } else {
                    members.add(&id, name, keys.clone())
                };
                added.map_err(|e| e.to_string())
            })?;
        }
        Request::RenameMember { id, name } => {
            state::check_name(name)?;
            cluster.change(|_, members| members.rename(id, name).map_err(|e| e.to_string()))?;
        }
        Request::RemoveMember { id } => cluster.remove(id)?,
        Request::GiveRole { id, role } => {
            cluster.change(|_, members| members.give_role(id, *role).map_err(|e| e.to_string()))?;
        }
        Request::MakeTeam {} => {
            cluster.change(|_, members| members.make_team().map_err(|e| e.to_string()))?;
        }
        Request::MergeMembers { from, members } => merge(&cluster, from, members)?,
        Request::Seen { seen, jobs } => {
            let seen = cluster.seen(seen)?;
            cluster.renew_and_drop(&seen)?;
            let jobs = cluster.heard_jobs(jobs, &seen)?;
            return Ok(Response::Seen { seen, jobs });
        }
        Request::TakeAuthority { from, authority } => {
            let members = cluster.change(|_, _| Ok(()))?.members;
            if members.get(from).is_none() {
                return Err(NOT_ANY_MORE.into());
            }
            if members.only_works(from) {
                return Err(ONLY_WORKS.into());
            }
            certificates::take(&cluster.0, authority.clone(), false)?;
        }
        Request::Join { members, authority } => {
            cluster.join(members, Some(authority))?;
            cluster.say_left(false)?;
        }
        Request::JoinToWork { members } => {
            cluster.join(members, None)?;
            cluster.say_left(false)?;
        }
        Request::LeftSeen {} => cluster.say_left(false)?,
        Request::Cluster {} => {}
        _ => return Err("that is not a request about the cluster".into()),
    }
    cluster.now()
}

/// What the saved cluster in a backup says of the box that was backed up:
/// its id, its name, and whether it had others with it.
pub fn of_backup(part: &[u8]) -> Result<(String, String, bool), String> {
    let damaged = |_| "the cluster in the backup is damaged".to_string();
    let part: serde_json::Value = serde_json::from_slice(part).map_err(damaged)?;
    let saved: Saved = serde_json::from_value(part["content"].clone()).map_err(damaged)?;
    let id = identity(&saved)?.known_by().id();
    let name = saved.members.get(&id).map(|member| member.name.clone());
    let others = saved.members.now().len() > 1;
    Ok((id, name.unwrap_or_default(), others))
}

/// Takes in the list that the box `from` sent.
fn merge(cluster: &Cluster, from: &str, theirs: &Members) -> Result<(), String> {
    check(theirs)?;
    cluster.change(|me, mine| {
        let joined = |members: &Members, id: &str| members.all().find(|(one, _)| *one == id).map(|(_, m)| m.joining);
        // what it sent may have been on its way while it was removed
        if mine.get(from).is_none() {
            return Err(NOT_ANY_MORE.into());
        }
        // and a machine nobody chose says nothing of who is in the cluster
        if mine.only_works(from) {
            return Err(ONLY_WORKS.into());
        }
        // a box that was removed could say that it joined again since. That
        // is for the box to tell that let it in again
        if from != me && joined(theirs, from) > joined(mine, from) {
            return Err("a box cannot say of itself that it joined again".into());
        }
        let before = mine.clone();
        mine.merge_at(theirs.clone(), MOST, now());
        let gone: Vec<String> = mine.all().map(|(id, _)| id.to_string()).collect();
        let gone: Vec<String> = gone
            .into_iter()
            .filter(|id| mine.was_removed(id) && before.get(id).is_some())
            .collect();
        // first what can fail and be done again, then the new authority
        let accounts = crate::accounts::Accounts::of(cluster.0.again());
        if mine.was_removed(me) {
            // whoever was copied here was let in by that cluster
            accounts.forget_copied()?;
        } else if !gone.is_empty() {
            for id in &gone {
                keep_given(cluster, &accounts, id);
            }
            accounts.forget_from(&gone)?;
        }
        if !gone.is_empty() {
            // every box counts on from its own, so that none is left with one
            // the removed box knows; then they settle on one of the new
            certificates::renew(&cluster.0)?;
        }
        if mine.was_removed(me) {
            cluster.say_left(true)?;
            *mine = Members::default();
            eprintln!("pipeosd: this box was removed from its cluster, and is by itself again");
        }
        Ok(())
    })?;
    Ok(())
}

/// Before the accounts forget where they were copied: what a box that is
/// taken out had is written down, also for copies made before that was done
/// at each copy. A list that cannot be written keeps no box in the cluster.
fn keep_given(cluster: &Cluster, accounts: &crate::accounts::Accounts, gone: &str) {
    let kept = accounts.copied_to(gone).and_then(|there| {
        if there.is_empty() {
            return Ok(());
        }
        crate::given::add(&cluster.0, gone, &there, &[])
    });
    if let Err(why) = kept {
        eprintln!("pipeosd: what a box that was taken out had is not written down: {why}");
    }
}

impl Cluster {
    /// Whether a box is another member at this moment. Whoever asks holds
    /// [`one_at_a_time`] for as long as the answer has to stay true.
    pub fn has_other(&self, id: &str) -> Result<bool, String> {
        let saved = self.change(|_, _| Ok(()))?;
        // not this box itself: a copy is for another, and comes from another.
        // And not a machine that came in by a pass: it is given no account
        // and no key, and gives none
        Ok(saved.members.get(id).is_some() && !saved.members.only_works(id) && identity(&saved)?.known_by().id() != id)
    }

    /// What this box does in the team, if it was given a role.
    pub fn role_of_this_box(&self) -> Result<Option<cluster::Role>, String> {
        let saved = self.change(|_, _| Ok(()))?;
        let id = identity(&saved)?.known_by().id();
        Ok(saved.members.get(&id).and_then(|member| member.role))
    }

    /// The cluster of the box whose saved state this is.
    pub fn of(state: State) -> Self {
        Cluster(state)
    }

    /// Whether there are other boxes in it.
    pub fn has_others(&self) -> Result<bool, String> {
        Ok(self.change(|_, _| Ok(()))?.members.now().len() > 1)
    }

    /// Gives this box a name: in the list too, where no other may have it.
    pub fn name_this_box(&self, name: &str) -> Result<(), String> {
        state::check_name(name)?;
        self.change(|me, members| match members.rename(me, name) {
            Ok(()) => Ok(()),
            Err(e) => Err(e.to_string()),
        })?;
        Ok(())
    }

    /// Keeps the later time for each other member, and forgets those of
    /// boxes that are none. All of them are held in memory, so that pages that
    /// are started again hear them as they were. They are written when a box
    /// is new or has gone quiet, and else once in [`SEEN_EVERY`]. What is
    /// kept is for show: a damaged one is begun again.
    fn seen(&self, told: &BTreeMap<String, u64>) -> Result<BTreeMap<String, u64>, String> {
        let saved = self.change(|_, _| Ok(()))?;
        let me = identity(&saved)?.known_by().id();
        let written: BTreeMap<String, u64> = match self.0.read(&SEEN) {
            Ok(content) => content
                .and_then(|content| serde_json::from_value(content).ok())
                .unwrap_or_default(),
            Err(state::StateError::Damaged(_)) => BTreeMap::new(),
            Err(e) => return Err(e.to_string()),
        };
        let mut all = HEARD.lock().unwrap_or_else(PoisonError::into_inner);
        let seen = all.entry(self.0.place().into()).or_default();
        for (id, at) in written.iter().chain(told) {
            let held = seen.entry(id.clone()).or_insert(*at);
            *held = (*held).max(*at);
        }
        seen.retain(|id, _| *id != me && saved.members.get(id).is_some());
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let due = |(id, at): (&String, &u64)| {
            let quiet = now.saturating_sub(*at) >= QUIET.as_secs();
            let later = if quiet { QUIET.as_secs() } else { SEEN_EVERY };
            written.get(id).is_none_or(|written| *at > written + later)
        };
        if seen.iter().any(due) || written.keys().any(|id| !seen.contains_key(id)) {
            let content = serde_json::to_value(&*seen).map_err(|e| e.to_string())?;
            self.0.write(&SEEN, content).map_err(|e| e.to_string())?;
        }
        Ok(seen.clone())
    }

    /// As [`Cluster::seen`], for the jobs each other member last said it
    /// has. They are written when they are not what was written, when the
    /// box that said them has gone quiet, and else once in [`SEEN_EVERY`].
    fn heard_jobs(
        &self,
        told: &BTreeMap<String, HeardJobs>,
        seen: &BTreeMap<String, u64>,
    ) -> Result<BTreeMap<String, HeardJobs>, String> {
        let written: BTreeMap<String, HeardJobs> = match self.0.read(&HEARD_JOBS) {
            Ok(content) => content
                .and_then(|content| serde_json::from_value(content).ok())
                .unwrap_or_default(),
            Err(state::StateError::Damaged(_)) => BTreeMap::new(),
            Err(e) => return Err(e.to_string()),
        };
        let mut all = JOBS.lock().unwrap_or_else(PoisonError::into_inner);
        let held = all.entry(self.0.place().into()).or_default();
        for (id, said) in written.iter().chain(told) {
            if held.get(id).is_none_or(|held| said.at > held.at) {
                held.insert(id.clone(), said.clone());
            }
        }
        // `seen` has the other members that were heard, and no one else
        held.retain(|id, _| seen.contains_key(id));
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let due = |(id, said): (&String, &HeardJobs)| {
            written.get(id).is_none_or(|written| {
                let quiet = seen
                    .get(id)
                    .is_some_and(|at| now.saturating_sub(*at) >= QUIET.as_secs());
                said.jobs != written.jobs
                    || said.owners != written.owners
                    || said.at > written.at + if quiet { 0 } else { SEEN_EVERY }
            })
        };
        if held.iter().any(due) || written.keys().any(|id| !held.contains_key(id)) {
            let content = serde_json::to_value(&*held).map_err(|e| e.to_string())?;
            self.0.write(&HEARD_JOBS, content).map_err(|e| e.to_string())?;
        }
        Ok(held.clone())
    }

    /// Takes a box out of the cluster.
    fn remove(&self, id: &str) -> Result<(), String> {
        self.change(|me, members| {
            if me == id {
                return Err("remove this box from the page of another one".into());
            }
            members.remove(id).map_err(|e| e.to_string())?;
            let accounts = crate::accounts::Accounts::of(self.0.again());
            keep_given(self, &accounts, id);
            accounts.forget_from(&[id.to_string()])?;
            // the box that is gone still has the old one's key. First the
            // new one: if it fails, the box is still there to be removed
            certificates::renew(&self.0)
        })?;
        Ok(())
    }

    /// For a box that was brought back from the backup of the box `dead`
    /// (#433): that one is taken out, if it is in the list still, and this
    /// one gets its name, if no other has it, and its role. This box's keys
    /// stay its own.
    pub fn take_place_of(&self, dead: &str, name: &str) -> Result<(), String> {
        let saved = self.change(|_, _| Ok(()))?;
        let me = identity(&saved)?.known_by().id();
        let role = saved.members.get(dead).and_then(|member| member.role);
        if dead != me && saved.members.get(dead).is_some() {
            self.remove(dead)?;
        }
        self.change(|me, members| {
            match members.rename(me, name) {
                Ok(()) | Err(cluster::NotDone::NameTaken) => {}
                Err(e) => return Err(e.to_string()),
            }
            if role.is_some() {
                members.give_role(me, role).map_err(|e| e.to_string())?;
            }
            Ok(())
        })?;
        Ok(())
    }

    /// Whether this box was taken out of a cluster, and nobody has said
    /// that they know. A part of its own, as [`SEEN`] is.
    fn say_left(&self, left: bool) -> Result<(), String> {
        if left || self.was_taken_out() {
            self.0.write(&LEFT, left.into()).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    fn was_taken_out(&self) -> bool {
        let kept = self.0.read(&LEFT).ok().flatten();
        kept.and_then(|left| left.as_bool()).unwrap_or(false)
    }

    fn now(&self) -> Result<Response, String> {
        let saved = self.change(|_, _| Ok(()))?;
        Ok(Response::Cluster {
            left: self.was_taken_out(),
            id: identity(&saved)?.known_by().id(),
            authority: which(&certificates::shared(&self.0)?),
            members: saved.members,
        })
    }

    /// Reads what is saved, making it the first time; lets `change` change
    /// the list; and saves what is different. This box is always in its own
    /// list, and its saved name is always the one the list has.
    fn change(&self, change: impl FnOnce(&str, &mut Members) -> Result<(), String>) -> Result<Saved, String> {
        let _one = CHANGING.lock().unwrap_or_else(PoisonError::into_inner);
        let (mut saved, before) = match self.0.read(&CLUSTER).map_err(|e| e.to_string())? {
            Some(content) => {
                let saved: Saved =
                    serde_json::from_value(content).map_err(|_| "the saved cluster is damaged".to_string())?;
                let before = saved.members.clone();
                (saved, Some(before))
            }
            None => {
                let seed = || SigningKey::new_seed().map(|seed| hex(&seed)).map_err(|e| e.to_string());
                let new = Saved {
                    ed25519: seed()?,
                    ml_dsa_87: seed()?,
                    members: Members::default(),
                };
                (new, None)
            }
        };
        let known_by = identity(&saved)?.known_by();
        let me = known_by.id();
        let given = self.0.read(&NAME).map_err(|e| e.to_string())?;
        let given = given.as_ref().and_then(serde_json::Value::as_str).map(str::to_string);
        ensure_here(&mut saved.members, &me, &known_by, given.as_deref())?;
        change(&me, &mut saved.members)?;
        ensure_here(&mut saved.members, &me, &known_by, given.as_deref())?;
        if before.as_ref() != Some(&saved.members) {
            let content = serde_json::to_value(&saved).map_err(|e| e.to_string())?;
            self.0.write(&CLUSTER, content).map_err(|e| e.to_string())?;
        }
        let listed = saved.members.get(&me).map(|member| member.name.clone());
        if listed != given
            && let Some(listed) = listed.filter(|name| *name != unnamed(&me))
        {
            self.0.write(&NAME, listed.into()).map_err(|e| e.to_string())?;
        }
        Ok(saved)
    }

    /// With an authority, as a box an Owner accepted; with none, as a
    /// machine that came in by a pass and is marked so in the list.
    fn join(&self, theirs: &Members, authority: Option<&SharedAuthority>) -> Result<(), String> {
        check(theirs)?;
        if !crate::accounts::Accounts::of(self.0.clone()).list()?.0.is_empty() {
            return Err("this box has an Owner already".into());
        }
        self.change(|me, mine| {
            if mine.now().len() > 1 {
                return Err("this box is in a cluster already".into());
            }
            if theirs.get(me).is_none() || theirs.now().len() < 2 {
                return Err("that list is not of a cluster with this box in it".into());
            }
            if authority.is_none() && !theirs.only_works(me) {
                return Err("that list does not say that this machine came in by a pass".into());
            }
            *mine = theirs.clone();
            // before the list is saved: a box that has the list and an
            // authority of its own could pass that on to all the others
            match authority {
                Some(authority) => certificates::take(&self.0, authority.clone(), true),
                None => Ok(()),
            }
        })?;
        Ok(())
    }
}

fn which(authority: &SharedAuthority) -> String {
    let digest = hex(&crypto::sha256(authority.certificate.as_bytes())[..16]);
    format!("{}-{digest}", authority.number)
}

/// What the list calls this box while nobody has given it a name.
fn unnamed(me: &str) -> String {
    format!("box-{}", &me[..4])
}

fn ensure_here(members: &mut Members, me: &str, known_by: &KnownBy, given: Option<&str>) -> Result<(), String> {
    if members.get(me).is_none() {
        let (ed25519, ml_dsa_87) = known_by.as_text();
        let name = given.map_or_else(|| unnamed(me), str::to_string);
        members
            .add(me, &name, Authority { ed25519, ml_dsa_87 })
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn identity(saved: &Saved) -> Result<Identity, String> {
    let seed = |text: &str| -> Option<[u8; SEED_LEN]> { unhex(text)?.try_into().ok() };
    let (Some(ed25519), Some(ml_dsa_87)) = (seed(&saved.ed25519), seed(&saved.ml_dsa_87)) else {
        return Err("the saved cluster is damaged".into());
    };
    Identity::from_seeds(&ed25519, &ml_dsa_87).map_err(|e| e.to_string())
}

/// The id that two keys' fingerprints stand for.
fn id_of(keys: &Authority) -> Option<String> {
    Some(KnownBy::from_text(&keys.ed25519, &keys.ml_dsa_87)?.id())
}

/// Whether a list from another box can be taken in at all.
fn check(members: &Members) -> Result<(), String> {
    if members.all().count() > MOST {
        return Err("that list of boxes is too long".into());
    }
    for (id, member) in members.all() {
        state::check_name(&member.name)?;
        let sane = member.place.max(member.joining).max(member.renamed) <= HIGHEST;
        if !sane || id_of(&member.authority).as_deref() != Some(id) {
            return Err("that list of boxes has a record that cannot be right".into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_box(name: &str) -> State {
        let dir = std::env::temp_dir().join(format!("cluster-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        State::at(&dir)
    }

    fn ask(state: &State, request: &Request) -> Result<(String, Members, String), String> {
        match answer(request, state.clone())? {
            Response::Cluster {
                id, members, authority, ..
            } => Ok((id, members, authority)),
            other => panic!("{other:?}"),
        }
    }

    fn authority(state: &State) -> SharedAuthority {
        certificates::shared(state).unwrap()
    }

    /// Box one accepts box two.
    fn joined(name: &str) -> (State, State, String) {
        let (one, two) = (a_box(&format!("{name}-1")), a_box(&format!("{name}-2")));
        Cluster::of(one.clone()).name_this_box("desk").unwrap();
        let (id, members, _) = ask(&two, &Request::Cluster {}).unwrap();
        let keys = members.get(&id).unwrap().authority.clone();
        let add = Request::AddMember {
            name: "box-2".into(),
            keys,
            pass: None,
            no_disk: name.starts_with("blank"),
        };
        let (_, members, _) = ask(&one, &add).unwrap();
        let join = Request::Join {
            members,
            authority: authority(&one),
        };
        ask(&two, &join).unwrap();
        assert!(ask(&two, &join).is_err(), "once");
        (one, two, id)
    }

    #[test]
    fn the_record_of_a_machine_with_no_disk_is_renewed_while_it_is_heard_and_dropped_after() {
        let (one, _, two) = joined("blank");
        let ends = |state: &State| {
            ask(state, &Request::Cluster {})
                .unwrap()
                .1
                .get(&two)
                .map(|member| member.ends)
        };
        let first = ends(&one).unwrap().unwrap();
        assert!(first > now() && first <= now() + BLANK_LASTS);
        // close to its end, and heard: renewed. Not heard: left, then dropped
        let set = |ends: u64| {
            Cluster(one.clone())
                .change(|_, members| {
                    let mut list: serde_json::Value = serde_json::to_value(&*members).unwrap();
                    list[&two]["ends"] = ends.into();
                    *members = serde_json::from_value(list).unwrap();
                    Ok(())
                })
                .unwrap();
        };
        let heard = |at: u64| {
            Cluster(one.clone())
                .renew_and_drop(&BTreeMap::from([(two.clone(), at)]))
                .unwrap()
        };
        set(now() + 10);
        heard(now());
        assert!(ends(&one).unwrap().unwrap() > now() + BLANK_RENEWED_BELOW);
        set(now() + 10);
        heard(now() - 2 * HEARD_WITHIN);
        assert!(ends(&one).unwrap().unwrap() <= now() + 10);
        set(now() - 1);
        heard(now() - 2 * HEARD_WITHIN);
        assert_eq!(ends(&one), None, "gone from the list, not marked removed");
    }

    #[test]
    fn a_time_heard_is_held_at_once_and_written_now_and_then() {
        let (one, _, two) = joined("heard");
        let tell = |at: u64| {
            let seen = BTreeMap::from([(two.clone(), at)]);
            let jobs = BTreeMap::new();
            match answer(&Request::Seen { seen, jobs }, one.clone()).unwrap() {
                Response::Seen { seen, .. } => seen[&two],
                other => panic!("{other:?}"),
            }
        };
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs();
        assert_eq!(tell(now), now);
        assert_eq!(tell(now + 3), now + 3);
        let written = one.read(&SEEN).unwrap().unwrap();
        assert_eq!(written[&two], now, "the stick is not written for each");
    }

    #[test]
    fn a_box_that_joins_has_the_list_the_name_and_the_authority() {
        let (one, two, id) = joined("joins");
        assert_eq!(
            ask(&one, &Request::Cluster {}).unwrap().1,
            ask(&two, &Request::Cluster {}).unwrap().1
        );
        assert_eq!(two.read(&NAME).unwrap().unwrap(), "box-2");
        assert_eq!(authority(&one), authority(&two));
        let rename = Request::RenameMember {
            id,
            name: "kitchen".into(),
        };
        let (_, members, _) = ask(&one, &rename).unwrap();
        ask(
            &two,
            &Request::MergeMembers {
                from: ask(&one, &Request::Cluster {}).unwrap().0,
                members,
            },
        )
        .unwrap();
        assert_eq!(two.read(&NAME).unwrap().unwrap(), "kitchen", "renamed from another box");
        assert!(Cluster::of(two).name_this_box("desk").is_err(), "taken");
    }

    #[test]
    fn a_removed_box_is_by_itself_and_its_authority_is_worth_nothing_more() {
        let (one, two, id) = joined("removed");
        let before = authority(&one);
        let (_, members, number) = ask(&one, &Request::RemoveMember { id: id.clone() }).unwrap();
        assert!(number.starts_with("1-"));
        assert_ne!(authority(&one).certificate, before.certificate);
        assert!(answer(&Request::SharedAuthority { to: id.clone() }, one.clone()).is_err());
        // it says that it joined again, to a box that has not heard yet
        let (_, mut again, _) = ask(&two, &Request::Cluster {}).unwrap();
        let keys = again.get(&id).unwrap().authority.clone();
        again.remove(&id).unwrap();
        again.add(&id, "box-2", keys).unwrap();
        let claim = Request::MergeMembers {
            from: id.clone(),
            members: again,
        };
        assert!(ask(&one, &claim).is_err());
        let from = ask(&one, &Request::Cluster {}).unwrap().0;
        let (me, left, _) = ask(&two, &Request::MergeMembers { from, members }).unwrap();
        assert_eq!((me, left.now().len()), (id, 1));
        assert_ne!(authority(&two).certificate, authority(&one).certificate);
    }

    #[test]
    fn a_box_brought_back_takes_the_dead_ones_name_and_role_and_not_its_keys() {
        let (one, two, id) = joined("replaced");
        let role = Request::GiveRole {
            id: id.clone(),
            role: Some(cluster::Role::Builder),
        };
        ask(&one, &role).unwrap();
        let (me, ..) = ask(&one, &Request::Cluster {}).unwrap();
        // what the first box's backup says of it
        let part = std::fs::read(one.place().join(CLUSTER.name)).unwrap();
        assert_eq!(of_backup(&part).unwrap(), (me.clone(), "desk".into(), true));
        let (_, members, _) = ask(&two, &Request::Cluster {}).unwrap();
        assert!(members.get(&me).is_some());
        Cluster::of(two.clone()).take_place_of(&me, "desk").unwrap();
        let (still, members, _) = ask(&two, &Request::Cluster {}).unwrap();
        assert_eq!(still, id, "its keys are its own");
        assert!(members.was_removed(&me));
        assert_eq!(members.get(&id).unwrap().name, "desk");
        // and the box that was replaced hears of it, and says so
        let left = |state: &State| match answer(&Request::Cluster {}, state.clone()).unwrap() {
            Response::Cluster { left, .. } => left,
            other => panic!("{other:?}"),
        };
        assert!(!left(&one));
        ask(&one, &Request::MergeMembers { from: id, members }).unwrap();
        assert!(left(&one));
        ask(&one, &Request::LeftSeen {}).unwrap();
        assert!(!left(&one));
    }

    #[test]
    fn a_record_with_somebody_elses_keys_is_not_taken_in() {
        let (one, two, id) = joined("forged");
        let (me, members, _) = ask(&one, &Request::Cluster {}).unwrap();
        let mut forged = serde_json::to_value(&members).unwrap();
        forged[&id]["authority"] = forged[&me]["authority"].clone();
        let members = serde_json::from_value(forged).unwrap();
        assert!(ask(&two, &Request::MergeMembers { from: me, members }).is_err());
    }
}
