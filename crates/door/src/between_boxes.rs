//! What the boxes of a cluster hand each other.

use serde::{Deserialize, Serialize};

use crate::{ListedJob, Person, Role, Secret};

/// An account on its way to another box of the cluster, when an Owner copies
/// it (`docs/cluster.md` section 8). The password is as it is kept: not the
/// one that is typed, and enough to guess at it without being counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountCopy {
    /// The person's name.
    pub name: String,
    /// What they may do.
    pub role: Role,
    /// Their password, as it is kept.
    pub password: Secret,
}

/// An account another box copied, and the id of that box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copied {
    /// The box it was made on.
    pub from: String,
    /// The account as that box has it.
    pub account: AccountCopy,
}

/// A box that was taken out of the cluster, and what it was given
/// (`docs/cluster.md` section 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakenOut {
    /// Its id.
    pub id: String,
    /// What it went by.
    pub name: String,
    /// When it was taken out, in seconds since 1970.
    pub at: u64,
    /// The names of the accounts that were copied to it.
    pub accounts: Vec<String>,
    /// The names of the keys it was given.
    pub keys: Vec<String>,
}

/// The jobs a box last said it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeardJobs {
    /// When it said so, in seconds since 1970.
    pub at: u64,
    /// Them.
    pub jobs: Vec<ListedJob>,
    /// Who was an Owner there then, and so may be told of them.
    #[serde(default)]
    pub owners: Vec<Person>,
}

/// Something a person asked the team for (#578).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamAsk {
    /// What the coordinator knows it by.
    pub id: String,
    /// When, in seconds since 1970.
    pub at: u64,
    /// Who asked.
    pub by: String,
    /// What for, in their words.
    pub text: String,
    /// The repository at GitHub it is for, as `owner/name`.
    pub repository: String,
    /// The branch the work starts from and is offered against. Empty: the
    /// repository's main one.
    #[serde(default)]
    pub branch: String,
    /// Whether a person merges what the tester passed, and not the tester.
    #[serde(default)]
    pub person_merges: bool,
}

/// The name under which a box hands the others a cluster key of pipe's, the
/// way it hands them a key for jobs ([`crate::Request::TakeKey`]). No box keeps
/// it: each shows it to pipe once, and keeps the key pipe gives that box
/// alone as its `PIPE_RELAY_TOKEN`.
pub const PIPE_CLUSTER_SHARED_AS: &str = "PIPE_CLUSTER_KEY";

/// The name under which a box hands the public key for ssh to the other
/// boxes of its cluster, the way it hands them a key for jobs
/// ([`crate::Request::TakeKey`]). It is not a key for jobs, and is in no list of
/// those.
pub const REMOTE_SHARED_AS: &str = "REMOTE_SSH_KEY";

/// The authority that signs for `pipeos.local`, which the boxes of a cluster
/// share (`docs/cluster.md` section 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedAuthority {
    /// How many came before it. Of two, the boxes take the later one.
    pub number: u64,
    /// Its certificate, PEM text.
    pub certificate: String,
    /// Its key, PEM text.
    pub key: Secret,
}

/// What a machine that was started with a pass shows for it (#746): not the
/// pass, which anybody on the network could then use, but what only a
/// holder of it can work out for this one connection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassShown {
    /// What it worked out.
    pub proof: String,
    /// What both ends of the connection know of it, and nobody between.
    pub tied: String,
}

/// A pass that holds (#746).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PassNow {
    /// How many machines it lets in.
    pub machines: u32,
    /// How many it has let in.
    pub used: u32,
    /// When it ends, in seconds since 1970; the machines leave then.
    pub until: u64,
}
