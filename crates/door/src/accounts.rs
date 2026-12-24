//! Who may sign in, and what they may do.

use std::time::Duration;

use serde::{Deserialize, Serialize};

/// How long working on a password may take. It is made slow to work out on
/// purpose, and a slow or busy box needs more than [`crate::TIMEOUT`] for it: one
/// that did could not be given its first Owner (2026-12-21).
pub const PASSWORD_LIMIT: Duration = Duration::from_secs(60);

/// A password or a recovery code on its way through the door. It is not shown
/// where a request or an answer is printed for a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// Wraps the text.
    #[must_use]
    pub fn new(text: String) -> Self {
        Secret(text)
    }

    /// The text itself.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// What a person may do on this box. The table is the dashboard's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Everything.
    Owner,
    /// Sees results, approves or rejects them, and asks for jobs.
    Reviewer,
    /// Sees how the box is, and what was published.
    Viewer,
}

/// Someone who may sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    /// The person's name, as they typed it.
    pub name: String,
    /// What they may do.
    pub role: Role,
    /// Another number after each change to the account, so that whoever signed
    /// in before the change is not taken for signed in after it.
    pub change: u64,
    /// The id of the box it was copied from, if it was not made here.
    #[serde(default)]
    pub from: Option<String>,
    /// The ids of the boxes it was copied to from here.
    #[serde(default)]
    pub copied_to: Vec<String>,
}

/// Who somebody is across the boxes of a cluster: a copied account has the
/// same name on each, and was made on the same box. Two accounts made apart
/// with one name are two people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    /// Their name, as that box has it.
    pub name: String,
    /// The id of the box their account was made on.
    pub made_on: String,
}
