//! The data volume, the sticks and the backup.

use serde::{Deserialize, Serialize};

/// How a box found its data volume when it started (#439).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VolumeState {
    /// Encrypted, and this machine's security chip opened it.
    Encrypted,
    /// Not encrypted: the stick is from before volumes were.
    Plain,
    /// Encrypted, and this machine's chip does not open it: the stick is
    /// from another machine, or the chip was cleared.
    Locked,
    /// New, and not made: the machine has no security chip that works.
    NoChip,
}

impl VolumeState {
    /// Whether the box is without its data volume, so that nothing it is
    /// given would be kept: it waits for a person, and for nothing else.
    #[must_use]
    pub fn is_shut(self) -> bool {
        matches!(self, Self::Locked | Self::NoChip)
    }
}

/// A stick, or for the installer an internal drive, that a new one could be
/// made on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlankStick {
    /// What to call it when asking for it to be written.
    pub id: String,
    /// What it says it is: its maker and model.
    pub what: String,
    /// Its size, in bytes.
    pub size: u64,
    /// It has no partitions, and nothing but zeros at its start. One that is
    /// not empty may hold something.
    pub empty: bool,
    /// It is a drive inside the machine, not a USB stick.
    #[serde(default)]
    pub internal: bool,
}

/// How a backup went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupRun {
    /// When, in seconds since 1970.
    pub at: u64,
    /// Why it failed, if it did.
    pub problem: Option<String>,
    /// When the last one that worked was made, if one ever was.
    #[serde(default)]
    pub good: Option<u64>,
}
