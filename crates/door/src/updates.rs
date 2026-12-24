//! Updates, the health verdict, and what the box noticed.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long the health verdict may take. A check that has not finished by
/// then has failed. Whoever asks for the verdict waits this long and
/// [`crate::TIMEOUT`] more.
pub const HEALTH_LIMIT: Duration = Duration::from_secs(30);

/// How long writing an image to a slot and reading it back may take. A slow
/// stick needs minutes for it.
pub const UPDATE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// What a notice is about (#394). Names and nothing else: no key, password
/// or recovery code, and no words from whatever went wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Noticed {
    /// A job's runs did not work.
    JobFailed {
        /// Its name.
        job: String,
    },
    /// A job waits for a key that the box does not hold.
    KeyWaits {
        /// Its name.
        job: String,
    },
    /// Less than a twentieth of the disk is left.
    DiskFull {},
    /// A version that was tried did not stay.
    Rejected {
        /// Which.
        version: String,
    },
    /// The last backup did not work.
    BackupFailed {},
    /// The clock cannot be right.
    ClockWrong {},
    /// The health check did not pass.
    Unwell {},
    /// Another box of the cluster is not answering.
    Silent {
        /// What the box goes by.
        name: String,
    },
    /// What still needed attention on a day: the daily summary.
    Summary {
        /// What did.
        items: Vec<Noticed>,
        /// How many more there were than are listed.
        more: usize,
    },
}

/// One entry of the list the box keeps of what happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// A higher number was noticed later.
    pub id: u64,
    /// When, in seconds since 1970.
    pub at: u64,
    /// When it was over, or nothing while it goes on.
    pub over: Option<u64>,
    /// What.
    pub what: Noticed,
    /// Why a job did not work, from its history, for an Owner.
    pub why: Option<String>,
}

/// What became of a version that was tried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Tried {
    /// The version.
    pub version: String,
    /// Whether the box stayed on it.
    pub kept: bool,
    /// If it did not: why, in words a person can read.
    pub reason: Option<String>,
}

/// The health verdict. There is no third answer: a check that could not be
/// made, or did not finish in time, is a fail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Verdict {
    /// Every check passed.
    Pass {},
    /// The first check on the list that did not pass.
    Fail {
        /// Which check, in the words the list uses.
        check: String,
        /// Why, in words a person can read.
        reason: String,
    },
}
