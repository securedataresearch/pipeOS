//! The member list (`docs/cluster.md` section 4).
//!
//! Every box has its own copy and no copy is the master. Two copies are
//! merged record by record, and merging gives the same list whichever way
//! round and however often it is done. That is what lets boxes pass the list
//! on without anyone being in charge.

use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::collections::btree_map::Entry;
use std::fmt;

use serde::{Deserialize, Serialize};

/// The fingerprints of a box's two public keys, as hexadecimal text.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Authority {
    /// Of its Ed25519 key.
    pub ed25519: String,
    /// Of its ML-DSA-87 key.
    pub ml_dsa_87: String,
}

/// What a box does in a team (#578): four boxes that build something
/// together, each an assistant with a job of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Turns a request into pieces of work and hands them out.
    Coordinator,
    /// Writes a piece and offers it.
    Builder,
    /// Tries what was offered, and takes it or sends it back.
    Tester,
    /// Runs what was taken, for the office to open.
    Runner,
    /// The tester's work and the runner's on one box: the third box of a
    /// team of three. (Last, so that the lists boxes already hold read as
    /// they did.)
    TesterAndRunner,
    /// A role this version does not know: a later one gave it. The box is
    /// kept, with the rest of the list, and does nothing for the team until
    /// it is updated.
    #[serde(other)]
    Unknown,
}

impl Role {
    /// The roles of a team of four boxes, in the order they are given.
    pub const ALL: [Role; 4] = [Role::Coordinator, Role::Builder, Role::Tester, Role::Runner];

    /// The roles of a team of three boxes: the third tests and runs.
    pub const OF_THREE: [Role; 3] = [Role::Coordinator, Role::Builder, Role::TesterAndRunner];

    /// Every role a box can be given.
    pub const EVERY: [Role; 5] = [
        Role::Coordinator,
        Role::Builder,
        Role::Tester,
        Role::Runner,
        Role::TesterAndRunner,
    ];

    /// The fewest boxes that make a team.
    pub const FEWEST: usize = Self::OF_THREE.len();

    /// Whether boxes with these roles are a team: somebody hands out the
    /// work, somebody writes it, and it is tested and run.
    #[must_use]
    pub fn are_a_team(held: &[Role]) -> bool {
        let all = |roles: &[Role]| roles.iter().all(|role| held.contains(role));
        all(&Self::ALL) || all(&Self::OF_THREE)
    }

    /// As it is written in a form and in the list.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Role::Unknown => "unknown",
            Role::Coordinator => "coordinator",
            Role::Builder => "builder",
            Role::Tester => "tester",
            Role::Runner => "runner",
            Role::TesterAndRunner => "tester-and-runner",
        }
    }

    /// The role of that name.
    #[must_use]
    pub fn named(name: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|role| role.name() == name)
    }

    /// As a page says it.
    #[must_use]
    pub fn called(self) -> &'static str {
        match self {
            Role::Unknown => "A role this version does not know",
            Role::Coordinator => "Coordinator",
            Role::Builder => "Builder",
            Role::Tester => "Tester",
            Role::Runner => "Runs the app",
            Role::TesterAndRunner => "Tests and runs the app",
        }
    }
}

/// One box, as the list has it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Member {
    /// The name its Owner gave it.
    pub name: String,
    /// How many times it has been renamed: of two names, the one given last.
    pub renamed: u32,
    /// What it proves who it is with.
    pub authority: Authority,
    /// Its place in the join order, from 1.
    pub place: u32,
    /// How many times it has joined. A removal wins over everything but a
    /// later joining, which is how a box removed by mistake comes back.
    pub joining: u32,
    /// An Owner removed it. The record stays, so that an old copy of the
    /// list cannot bring the box back.
    pub removed: bool,
    /// What it does in the team, if an Owner gave it a role.
    #[serde(default)]
    pub role: Option<Role>,
    /// How many times its role was set: of two, the one set last.
    #[serde(default)]
    pub roled: u32,
    /// When the record ends, in seconds since 1970: once that is past, every
    /// box drops it. With none it lasts. Not written when there is none, so
    /// that a box on the version before still reads a list without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends: Option<u64>,
    /// Whether an Owner switched on that machines with no disk start from
    /// this box. Which one box does is [`Members::serving`]. Neither this
    /// nor `served` is written while nobody set it, so that a box on the
    /// version before still reads the list.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub serves: bool,
    /// Which setting of that switch, counted over the whole list, was the
    /// last for this box: of two, the one set last.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub served: u32,
    /// It is a program on a computer that is not a box
    /// (`scripts/start-machines`): it holds the cluster and does none of
    /// its work, so it gets no role. It says so itself, and it stays so.
    /// Not written while it is not, as above.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub no_work: bool,
    /// It came in by a pass and not by an Owner's yes for it (#746): until
    /// this time, in seconds since 1970, it is given work and nothing else,
    /// and then its record ends. What it says of the list is not taken in.
    /// Not written while there is none, as above.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub works_until: Option<u64>,
}

#[expect(clippy::trivially_copy_pass_by_ref, reason = "serde hands it a reference")]
fn is_zero(count: &u32) -> bool {
    *count == 0
}

impl Member {
    /// Whether the record's end is past.
    fn ended(&self, now: u64) -> bool {
        self.ends.is_some_and(|ends| ends < now)
    }

    /// What two copies of one box's record come to.
    fn merge(self, other: Self) -> Self {
        match self.joining.cmp(&other.joining) {
            Ordering::Greater => return self,
            Ordering::Less => return other,
            Ordering::Equal => {}
        }
        let (renamed, name) = (self.renamed, self.name).max((other.renamed, other.name));
        // of two copies set as often, the one that knows the role is kept
        let known = |role: Option<Role>| role != Some(Role::Unknown);
        let (roled, _, role) =
            (self.roled, known(self.role), self.role).max((other.roled, known(other.role), other.role));
        // of two set as often, the one that is on
        let (served, serves) = (self.served, self.serves).max((other.served, other.serves));
        Member {
            name,
            renamed,
            role,
            roled,
            // the same in both, unless somebody has been at one of them; then
            // at least every box comes to the same answer
            authority: self.authority.min(other.authority),
            place: self.place.min(other.place),
            joining: self.joining,
            removed: self.removed || other.removed,
            // the later end, and to last is the latest of all
            ends: self.ends.zip(other.ends).map(|(one, two)| one.max(two)),
            serves,
            served,
            no_work: self.no_work || other.no_work,
            // once it is so on one box it is so on all, and the earlier end
            works_until: match (self.works_until, other.works_until) {
                (Some(one), Some(two)) => Some(one.min(two)),
                (one, two) => one.or(two),
            },
        }
    }
}

/// The highest place and count that a record may have. No real cluster comes
/// near it; a list with more was made to do harm, and is refused.
pub const HIGHEST: u32 = 1 << 20;

/// Why the list was not changed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotDone {
    /// The box is in the cluster already.
    Already,
    /// No such box is in the cluster.
    NotAMember,
    /// Another box in the cluster has that name.
    NameTaken,
    /// A team is three boxes or four, and the cluster has fewer.
    TooFew,
    /// The record has been changed as often as a record may be.
    TooOften,
    /// The box's record lasts, and is never given an end.
    Lasts,
    /// The box's record ends: a machine with no disk, which has no system
    /// to hand out.
    Ends,
    /// It does no work, so it has no role.
    NoWork,
    /// It came in by a pass: it is given work, and no role.
    OnlyWorks,
}

impl fmt::Display for NotDone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Already => "that box is in the cluster already",
            Self::NotAMember => "that box is not in the cluster",
            Self::NameTaken => "another box in the cluster has that name",
            Self::TooFew => "a team is three boxes or four, and this cluster has fewer",
            Self::TooOften => "that box has been changed too often",
            Self::Lasts => "that box's record lasts, and is given no end",
            Self::Ends => "that machine has no disk, and no machine can start from it",
            Self::NoWork => "that member is a program on a computer, which holds the cluster and does none of its work",
            Self::OnlyWorks => "that machine came in by a pass: it is given work, and no role",
        })
    }
}

/// The list: a record for every box that is, or was, in the cluster, by the
/// box's permanent id.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Members(BTreeMap<String, Member>);

impl Members {
    /// The boxes in the cluster now, in the order they joined. Two that were
    /// given the same place, on two halves of a split network, go by id.
    pub fn now(&self) -> Vec<(&str, &Member)> {
        let mut now: Vec<_> = self
            .0
            .iter()
            .filter(|(_, member)| !member.removed)
            .map(|(id, member)| (id.as_str(), member))
            .collect();
        now.sort_by_key(|(id, member)| (member.place, *id));
        now
    }

    /// Every record, with those of boxes that were removed.
    pub fn all(&self) -> impl Iterator<Item = (&str, &Member)> {
        self.0.iter().map(|(id, member)| (id.as_str(), member))
    }

    /// The list with one record only: all that a box which was removed is
    /// still told.
    pub fn only(&self, id: &str) -> Self {
        Members(
            self.0
                .get_key_value(id)
                .map(|(id, member)| (id.clone(), member.clone()))
                .into_iter()
                .collect(),
        )
    }

    /// A box in the cluster now.
    pub fn get(&self, id: &str) -> Option<&Member> {
        self.0.get(id).filter(|member| !member.removed)
    }

    /// Whether the box was in this cluster and an Owner removed it.
    pub fn was_removed(&self, id: &str) -> bool {
        self.0.get(id).is_some_and(|member| member.removed)
    }

    /// Adds a box, at the end of the join order.
    pub fn add(&mut self, id: &str, name: &str, authority: Authority) -> Result<(), NotDone> {
        self.join(id, name, authority, None)
    }

    /// Adds a box whose record ends at `ends`, in seconds since 1970, unless
    /// it is renewed. A box that was removed and whose record lasts is not
    /// added so: its removal would be dropped with the record, and an old
    /// copy of the list could then bring the box back.
    pub fn add_until(&mut self, id: &str, name: &str, authority: Authority, ends: u64) -> Result<(), NotDone> {
        if self
            .0
            .get(id)
            .is_some_and(|there| there.removed && there.ends.is_none())
        {
            return Err(NotDone::Lasts);
        }
        self.join(id, name, authority, Some(ends))
    }

    /// Adds a machine that came in by a pass: its record ends at `ends`
    /// unless it is renewed, and at `until` whatever is renewed.
    pub fn add_by_pass(
        &mut self,
        id: &str,
        name: &str,
        authority: Authority,
        ends: u64,
        until: u64,
    ) -> Result<(), NotDone> {
        self.add_until(id, name, authority, ends.min(until))?;
        if let Some(member) = self.0.get_mut(id) {
            member.works_until = Some(until);
        }
        Ok(())
    }

    /// Whether the box with this id came in by a pass, and so only works.
    #[must_use]
    pub fn only_works(&self, id: &str) -> bool {
        self.get(id).is_some_and(|member| member.works_until.is_some())
    }

    /// Moves the end of a box's record to `ends`, if that is later than the
    /// end it has.
    pub fn renew(&mut self, id: &str, ends: u64) -> Result<(), NotDone> {
        let member = self
            .0
            .get_mut(id)
            .filter(|member| !member.removed)
            .ok_or(NotDone::NotAMember)?;
        let had = member.ends.ok_or(NotDone::Lasts)?;
        // a pass's end is the last there is
        member.ends = Some(had.max(ends).min(member.works_until.unwrap_or(u64::MAX)));
        Ok(())
    }

    /// Takes out the records whose end is past, those of removed boxes too,
    /// and says whose they were. Their places among the most are free again.
    pub fn drop_ended(&mut self, now: u64) -> Vec<String> {
        let ended: Vec<String> = self
            .0
            .iter()
            .filter(|(_, member)| member.ended(now))
            .map(|(id, _)| id.clone())
            .collect();
        for id in &ended {
            self.0.remove(id);
        }
        ended
    }

    fn join(&mut self, id: &str, name: &str, authority: Authority, ends: Option<u64>) -> Result<(), NotDone> {
        if self
            .now()
            .iter()
            .any(|(other, member)| *other != id && member.name == name)
        {
            return Err(NotDone::NameTaken);
        }
        // at the highest place there may be several, and then they go by id
        let last = self.0.values().map(|member| member.place).max().unwrap_or(0);
        let place = last.saturating_add(1).min(HIGHEST);
        let mut member = Member {
            name: name.into(),
            renamed: 0,
            authority,
            place,
            joining: 1,
            removed: false,
            role: None,
            roled: 0,
            ends,
            serves: false,
            served: 0,
            no_work: false,
            works_until: None,
        };
        match self.0.entry(id.into()) {
            Entry::Occupied(there) if !there.get().removed => return Err(NotDone::Already),
            Entry::Occupied(there) if there.get().joining >= HIGHEST => return Err(NotDone::TooOften),
            Entry::Occupied(mut there) => {
                member.joining = there.get().joining + 1;
                // the switch is off, and its count stays, so that no switch
                // set before it becomes the last one again
                member.served = there.get().served;
                there.insert(member);
            }
            Entry::Vacant(free) => {
                free.insert(member);
            }
        }
        Ok(())
    }

    /// Gives a box another name.
    pub fn rename(&mut self, id: &str, name: &str) -> Result<(), NotDone> {
        if self
            .now()
            .iter()
            .any(|(other, member)| *other != id && member.name == name)
        {
            return Err(NotDone::NameTaken);
        }
        let member = self
            .0
            .get_mut(id)
            .filter(|member| !member.removed)
            .ok_or(NotDone::NotAMember)?;
        if member.renamed >= HIGHEST {
            return Err(NotDone::TooOften);
        }
        member.name = name.into();
        member.renamed += 1;
        Ok(())
    }

    /// Gives a box a role, or with none takes its role away. A role is one
    /// box's: the box that had it has none after.
    pub fn give_role(&mut self, id: &str, role: Option<Role>) -> Result<(), NotDone> {
        match self.get(id) {
            None => return Err(NotDone::NotAMember),
            Some(member) if member.no_work && role.is_some() => return Err(NotDone::NoWork),
            Some(member) if member.works_until.is_some() && role.is_some() => return Err(NotDone::OnlyWorks),
            Some(_) => {}
        }
        for (other, member) in &mut self.0 {
            let had = role.is_some() && member.role == role && other != id;
            if (other == id && member.role != role) || had {
                if member.roled >= HIGHEST {
                    return Err(NotDone::TooOften);
                }
                member.role = if other == id { role } else { None };
                member.roled += 1;
            }
        }
        Ok(())
    }

    /// Makes the cluster a team: the first four boxes that do work, in the
    /// order they joined, are given the four roles. A cluster of three is
    /// a team too, and its third box tests and runs.
    pub fn make_team(&mut self) -> Result<(), NotDone> {
        let working = self
            .now()
            .into_iter()
            .filter(|(_, member)| !member.no_work && member.works_until.is_none());
        let first: Vec<String> = working.take(4).map(|(id, _)| id.to_string()).collect();
        let roles: &[Role] = if first.len() >= Role::ALL.len() {
            &Role::ALL
        } else {
            &Role::OF_THREE
        };
        if first.len() < roles.len() {
            return Err(NotDone::TooFew);
        }
        for (id, role) in first.iter().zip(roles) {
            self.give_role(id, Some(*role))?;
        }
        Ok(())
    }

    /// Writes that this member holds the cluster and does none of its work.
    /// A role it had is taken from it. Whether the list changed.
    pub fn set_no_work(&mut self, id: &str) -> Result<bool, NotDone> {
        let member = self.get(id).ok_or(NotDone::NotAMember)?;
        if member.no_work {
            return Ok(false);
        }
        self.give_role(id, None)?;
        if let Some(member) = self.0.get_mut(id) {
            member.no_work = true;
        }
        Ok(true)
    }

    /// Switches on or off that machines with no disk start from a box. It is
    /// counted past every record in the list, so the switch set last is the
    /// newest whichever box it was set for.
    pub fn set_serving(&mut self, id: &str, on: bool) -> Result<(), NotDone> {
        let highest = self.highest_served();
        let member = self
            .0
            .get_mut(id)
            .filter(|member| !member.removed)
            .ok_or(NotDone::NotAMember)?;
        if member.ends.is_some() {
            return Err(NotDone::Ends);
        }
        if highest >= HIGHEST {
            return Err(NotDone::TooOften);
        }
        member.serves = on;
        member.served = highest + 1;
        Ok(())
    }

    /// The one box that machines with no disk start from, if any: the member
    /// whose switch was set last, if it was set on. Of two set at the same
    /// count, on two halves of a split network, the one with the smaller id.
    /// If the box it was set for last has been removed, none serves.
    #[must_use]
    pub fn serving(&self) -> Option<&str> {
        let highest = self.highest_served();
        self.0
            .iter()
            .find(|(_, member)| !member.removed && member.served == highest)
            .filter(|(_, member)| member.serves)
            .map(|(id, _)| id.as_str())
    }

    /// Over every record, those of removed boxes too.
    fn highest_served(&self) -> u32 {
        self.0.values().map(|member| member.served).max().unwrap_or(0)
    }

    /// Takes a box out of the cluster.
    pub fn remove(&mut self, id: &str) -> Result<(), NotDone> {
        let member = self
            .0
            .get_mut(id)
            .filter(|member| !member.removed)
            .ok_or(NotDone::NotAMember)?;
        member.removed = true;
        Ok(())
    }

    /// Takes in another box's copy. It says whether this one changed, which
    /// is when it is worth saving. Past `most` records, boxes this copy does
    /// not know are left out; what it knows is merged always, so a removal
    /// reaches a full list too.
    pub fn merge(&mut self, other: Self, most: usize) -> bool {
        // at the start of 1970 no record's end is past
        self.merge_at(other, most, 0)
    }

    /// As [`Self::merge`], at the time `now`, in seconds since 1970: a record
    /// of the other copy whose end is past is not taken in, so that an old
    /// copy cannot bring back one that was dropped.
    pub fn merge_at(&mut self, other: Self, most: usize, now: u64) -> bool {
        let mut changed = false;
        for (id, theirs) in other.0 {
            if theirs.ended(now) {
                continue;
            }
            if self.0.len() >= most && !self.0.contains_key(&id) {
                continue;
            }
            match self.0.entry(id) {
                Entry::Vacant(free) => {
                    free.insert(theirs);
                    changed = true;
                }
                Entry::Occupied(mut there) => {
                    let merged = there.get().clone().merge(theirs);
                    changed |= merged != *there.get();
                    there.insert(merged);
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn authority(of: &str) -> Authority {
        Authority {
            ed25519: format!("{of}-ed"),
            ml_dsa_87: format!("{of}-ml"),
        }
    }

    fn cluster(ids: &[&str]) -> Members {
        let mut members = Members::default();
        for id in ids {
            members.add(id, &format!("box-{id}"), authority(id)).unwrap();
        }
        members
    }

    fn ids(members: &Members) -> Vec<&str> {
        members.now().into_iter().map(|(id, _)| id).collect()
    }

    #[test]
    fn a_team_is_four_roles_and_a_role_given_later_wins_on_every_box() {
        let mut few = cluster(&["a", "b"]);
        assert_eq!(few.make_team(), Err(NotDone::TooFew));
        let roles = |members: &Members| -> Vec<Option<Role>> { members.now().iter().map(|(_, m)| m.role).collect() };
        // three are a team whose third box tests and runs; with a fourth,
        // the next press gives the four roles
        let mut three = cluster(&["a", "b", "c"]);
        three.make_team().unwrap();
        assert_eq!(roles(&three), Role::OF_THREE.map(Some));
        // a role from a later version does not cost the box its list, and
        // the copy that knows the role is the one kept
        let later: Member = serde_json::from_str(
            &serde_json::to_string(&three.now()[0].1)
                .unwrap()
                .replace("\"coordinator\"", "\"conductor\""),
        )
        .unwrap();
        assert_eq!(later.role, Some(Role::Unknown));
        assert_eq!(
            later.clone().merge(three.now()[0].1.clone()).role,
            Some(Role::Coordinator)
        );
        assert_eq!(Role::named("unknown"), None);

        assert!(
            Role::are_a_team(&Role::OF_THREE) && !Role::are_a_team(&[Role::Coordinator, Role::Builder, Role::Tester])
        );
        let mut one = cluster(&["a", "b", "c", "d", "e"]);
        one.make_team().unwrap();
        assert_eq!(
            roles(&one),
            [
                Some(Role::Coordinator),
                Some(Role::Builder),
                Some(Role::Tester),
                Some(Role::Runner),
                None
            ]
        );
        // on another box, meanwhile, the fifth is made the coordinator
        let mut two = one.clone();
        two.give_role("e", Some(Role::Coordinator)).unwrap();
        assert_eq!(two.get("a").unwrap().role, None, "a role is one box's");
        assert_eq!(two.give_role("z", Some(Role::Tester)), Err(NotDone::NotAMember));
        let both = merged(&one, &two);
        assert_eq!(roles(&both), roles(&two));
        // and a role is taken away
        two.give_role("e", None).unwrap();
        assert_eq!(merged(&both, &two).get("e").unwrap().role, None);
        // a list written before there were roles is read
        let old = r#"{"a":{"name":"desk","renamed":0,"authority":{"ed25519":"x","ml_dsa_87":"y"},"place":1,"joining":1,"removed":false}}"#;
        assert_eq!(
            serde_json::from_str::<Members>(old).unwrap().get("a").unwrap().role,
            None
        );
    }

    /// Both ways round, twice over, and by way of a third: always one list.
    fn merged(a: &Members, b: &Members) -> Members {
        let (mut one, mut two) = (a.clone(), b.clone());
        one.merge(b.clone(), 64);
        two.merge(a.clone(), 64);
        assert_eq!(one, two, "the order of merging made a difference");
        assert!(
            !one.merge(b.clone(), 64) && !one.merge(a.clone(), 64),
            "merging again changed it"
        );
        one
    }

    #[test]
    fn boxes_added_on_two_halves_of_a_split_network_are_both_in_it() {
        let start = cluster(&["a"]);
        let (mut left, mut right) = (start.clone(), start);
        left.add("z", "left", authority("z")).unwrap();
        right.add("c", "right", authority("c")).unwrap();
        assert_eq!(
            ids(&merged(&left, &right)),
            ["a", "c", "z"],
            "the same place: the lower id goes first"
        );
    }

    #[test]
    fn a_removal_wins_over_an_old_copy_and_a_later_joining_over_the_removal() {
        let old = cluster(&["a", "b", "c"]);
        let mut new = old.clone();
        new.remove("b").unwrap();
        let after = merged(&old, &new);
        assert_eq!(ids(&after), ["a", "c"]);
        assert!(after.was_removed("b"));

        let mut again = after.clone();
        again.add("b", "box-b", authority("b")).unwrap();
        assert_eq!(
            ids(&merged(&again, &old)),
            ["a", "c", "b"],
            "back, at the end of the order"
        );
        assert_eq!(ids(&merged(&again, &after)), ["a", "c", "b"]);
    }

    #[test]
    fn the_name_given_last_is_kept_and_a_name_is_given_once() {
        let old = cluster(&["a", "b"]);
        let mut new = old.clone();
        new.rename("b", "front-desk").unwrap();
        assert_eq!(merged(&old, &new).get("b").unwrap().name, "front-desk");
        assert_eq!(new.rename("a", "front-desk"), Err(NotDone::NameTaken));
        assert_eq!(new.add("c", "front-desk", authority("c")), Err(NotDone::NameTaken));
        assert_eq!(new.add("a", "other", authority("a")), Err(NotDone::Already));
        assert_eq!(new.remove("x"), Err(NotDone::NotAMember));
    }

    #[test]
    fn three_copies_changed_apart_come_to_one_list_in_any_order() {
        let start = cluster(&["a", "b", "c"]);
        let mut copies = [start.clone(), start.clone(), start];
        copies[0].rename("c", "kitchen").unwrap();
        copies[0].add("d", "box-d", authority("d")).unwrap();
        copies[1].remove("c").unwrap();
        copies[1].add("c", "cellar", authority("c")).unwrap();
        copies[2].remove("a").unwrap();
        let in_order = |order: [usize; 3]| {
            let mut list = Members::default();
            for copy in order {
                list.merge(copies[copy].clone(), 64);
            }
            list
        };
        let first = in_order([0, 1, 2]);
        for order in [[0, 2, 1], [1, 0, 2], [1, 2, 0], [2, 0, 1], [2, 1, 0]] {
            assert_eq!(in_order(order), first);
        }
        assert_eq!(ids(&first), ["b", "c", "d"]);
        assert_eq!(first.get("c").unwrap().name, "cellar");
    }

    #[test]
    fn an_ended_record_is_dropped_and_its_place_is_free() {
        let mut list = cluster(&["a"]);
        list.add_until("b", "blank", authority("b"), 100).unwrap();
        list.add_until("c", "gone", authority("c"), 100).unwrap();
        list.remove("c").unwrap();
        assert!(list.drop_ended(100).is_empty(), "its end is not past yet");
        let mut other = Members::default();
        other.add("d", "box-d", authority("d")).unwrap();
        assert!(!list.merge_at(other.clone(), 3, 101), "the list is full");
        assert_eq!(list.drop_ended(101), ["b", "c"]);
        assert_eq!(list.all().count(), 1, "taken out, not marked removed");
        assert!(list.merge_at(other, 3, 101));
        assert_eq!(ids(&list), ["a", "d"]);
    }

    #[test]
    fn an_old_copy_does_not_bring_an_ended_record_back() {
        let mut list = cluster(&["a"]);
        list.add_until("b", "blank", authority("b"), 100).unwrap();
        let old = list.clone();
        list.drop_ended(101);
        assert!(!list.merge_at(old.clone(), 64, 101));
        assert_eq!(ids(&list), ["a"]);
        // nor is it taken in by a box that never had it
        let mut never = cluster(&["a"]);
        assert!(!never.merge_at(old, 64, 101));
        assert_eq!(ids(&never), ["a"]);
    }

    #[test]
    fn a_renewal_made_on_one_box_reaches_another() {
        let mut one = cluster(&["a"]);
        one.add_until("b", "blank", authority("b"), 100).unwrap();
        let mut two = one.clone();
        one.renew("b", 200).unwrap();
        one.renew("b", 150).unwrap();
        assert_eq!(one.get("b").unwrap().ends, Some(200), "an end only moves later");
        assert_eq!(merged(&one, &two).get("b").unwrap().ends, Some(200));
        // even to a box whose own copy has ended and is not dropped yet
        assert!(two.merge_at(one, 64, 150));
        assert!(two.drop_ended(150).is_empty());
        assert_eq!(two.renew("z", 300), Err(NotDone::NotAMember));
        two.remove("b").unwrap();
        assert_eq!(two.renew("b", 300), Err(NotDone::NotAMember));
    }

    #[test]
    fn a_record_that_lasts_is_given_no_end() {
        let mut list = cluster(&["a", "b"]);
        let before = list.clone();
        assert_eq!(list.renew("a", 100), Err(NotDone::Lasts));
        assert!(list.drop_ended(u64::MAX).is_empty());
        assert_eq!(list, before);
        // a copy that gives it an end changes nothing, whichever way round
        let mut ending = cluster(&["b"]);
        ending.add_until("a", "box-a", authority("a"), 100).unwrap();
        assert_eq!(merged(&list, &ending).get("a").unwrap().ends, None);
        // and a removal that lasts is not made into one that ends
        list.remove("a").unwrap();
        assert_eq!(list.add_until("a", "box-a", authority("a"), 100), Err(NotDone::Lasts));
    }

    #[test]
    fn a_list_with_no_end_times_is_written_as_before() {
        let text = r#"{"a":{"name":"desk","renamed":0,"authority":{"ed25519":"x","ml_dsa_87":"y"},"place":1,"joining":1,"removed":false,"role":null,"roled":0}}"#;
        let mut list: Members = serde_json::from_str(text).unwrap();
        assert_eq!(serde_json::to_string(&list).unwrap(), text);
        assert_eq!(list.serving(), None);
        list.add_until("b", "blank", authority("b"), 100).unwrap();
        let with = serde_json::to_string(&list).unwrap();
        assert!(with.contains(r#""ends":100"#));
        assert!(!with.contains("serve"), "never switched on, so not written");
        assert_eq!(serde_json::from_str::<Members>(&with).unwrap(), list);
    }

    #[test]
    fn a_machine_that_came_in_by_a_pass_ends_with_it_gets_no_role_and_stays_so_on_every_box() {
        let mut list = cluster(&["a", "b", "c"]);
        list.add_by_pass("p", "box-4", authority("p"), 100, 1000).unwrap();
        assert!(list.only_works("p") && !list.only_works("a"));
        assert_eq!(list.give_role("p", Some(Role::Runner)), Err(NotDone::OnlyWorks));
        // four members, and a team of three: it is not one of the first four
        list.make_team().unwrap();
        assert_eq!(list.get("p").unwrap().role, None);
        // renewed while it is heard, and never past the pass's end
        list.renew("p", 900).unwrap();
        list.renew("p", 5000).unwrap();
        assert_eq!(list.get("p").unwrap().ends, Some(1000));
        assert_eq!(list.drop_ended(1001), vec!["p".to_string()]);
        // a copy of the list that does not say so does not undo it
        let mut list = cluster(&["a", "b"]);
        list.add_by_pass("p", "box-3", authority("p"), 100, 1000).unwrap();
        let mut other = list.clone();
        other.0.get_mut("p").unwrap().works_until = None;
        assert!(merged(&list, &other).only_works("p") && merged(&other, &list).only_works("p"));
        // and a list from before passes is read, and written as it was
        let plain = serde_json::to_string(&cluster(&["a"])).unwrap();
        assert!(!plain.contains("works_until"));
    }

    #[test]
    fn switching_serving_on_on_a_second_box_moves_it_and_off_leaves_nobody() {
        let mut one = cluster(&["a", "b", "c"]);
        assert_eq!(one.serving(), None);
        one.set_serving("b", true).unwrap();
        assert_eq!(one.serving(), Some("b"));
        let mut two = one.clone();
        two.set_serving("c", true).unwrap();
        assert_eq!(merged(&one, &two).serving(), Some("c"));
        assert!(two.get("b").unwrap().serves, "nothing is written to the first");
        two.set_serving("c", false).unwrap();
        assert_eq!(merged(&one, &two).serving(), None);
        // off for a box that does not serve is the switch set last, too
        one.set_serving("a", false).unwrap();
        assert_eq!(one.serving(), None);
    }

    #[test]
    fn two_boxes_that_switched_serving_on_at_the_same_count_agree() {
        let start = cluster(&["a", "b", "c"]);
        let (mut left, mut right) = (start.clone(), start);
        left.set_serving("c", true).unwrap();
        right.set_serving("b", true).unwrap();
        assert_eq!(merged(&left, &right).serving(), Some("b"));
    }

    #[test]
    fn a_removed_box_never_serves_and_its_count_still_counts() {
        let mut list = cluster(&["a", "b"]);
        list.set_serving("a", true).unwrap();
        list.set_serving("b", true).unwrap();
        let old = list.clone();
        list.remove("b").unwrap();
        assert_eq!(merged(&list, &old).serving(), None);
        assert_eq!(list.set_serving("b", true), Err(NotDone::NotAMember));
        // nor does the first serve again when the removed one comes back
        list.add("b", "box-b", authority("b")).unwrap();
        assert_eq!(merged(&list, &old).serving(), None);
        list.set_serving("a", true).unwrap();
        assert_eq!(merged(&list, &old).serving(), Some("a"));
    }

    #[test]
    fn a_member_that_does_no_work_gets_no_role_and_stays_so_on_every_box() {
        let mut list = cluster(&["a", "b", "c", "d", "e"]);
        list.give_role("a", Some(Role::Tester)).unwrap();
        let before = list.clone();
        assert_eq!(list.set_no_work("a"), Ok(true));
        assert_eq!(list.set_no_work("a"), Ok(false));
        assert_eq!(list.get("a").unwrap().role, None);
        assert_eq!(list.give_role("a", Some(Role::Tester)), Err(NotDone::NoWork));
        list.make_team().unwrap();
        let with_roles: Vec<&str> = list
            .now()
            .into_iter()
            .filter(|(_, one)| one.role.is_some())
            .map(|(id, _)| id)
            .collect();
        assert_eq!(with_roles, ["b", "c", "d", "e"]);
        // a copy of the list from before does not undo it
        list.merge_at(before, 64, 0);
        assert!(list.get("a").unwrap().no_work);
        assert_eq!(list.get("a").unwrap().role, None);
        assert_eq!(list.set_no_work("z"), Err(NotDone::NotAMember));
    }

    #[test]
    fn a_machine_with_no_disk_does_not_serve() {
        let mut list = cluster(&["a"]);
        list.add_until("b", "blank", authority("b"), 100).unwrap();
        let before = list.clone();
        assert_eq!(list.set_serving("b", true), Err(NotDone::Ends));
        assert_eq!(list.set_serving("z", true), Err(NotDone::NotAMember));
        assert_eq!(list, before);
    }

    #[test]
    fn it_is_the_same_list_after_being_written_and_read() {
        let mut list = cluster(&["a", "b"]);
        list.remove("a").unwrap();
        let text = serde_json::to_string(&list).unwrap();
        assert_eq!(serde_json::from_str::<Members>(&text).unwrap(), list);
    }
}
