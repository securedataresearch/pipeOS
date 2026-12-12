//! The saved state: what differs from box to box and must outlive a restart.
//!
//! It is a fixed list of named parts, each one file in the state
//! directory on the data volume, and each carrying a format number
//! (`docs/boot-and-update.md` sections 6 and 7). This version knows, for
//! each part, the number it writes and the numbers it can read. A part with
//! a number it cannot read is left exactly as it is: it is never guessed at
//! and never written over.
//!
//! A part is written beside itself and renamed into place, so a power cut
//! leaves the old part or the new one, whole.

use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// One named part of the saved state.
#[derive(Debug)]
pub struct Part {
    /// The part's name, which is also its file's name.
    pub name: &'static str,
    /// The format number this version writes.
    pub writes: u32,
    /// The format numbers this version can read.
    pub reads: RangeInclusive<u32>,
}

/// The box's name.
pub const NAME: Part = Part {
    name: "name",
    writes: 1,
    reads: 1..=1,
};

/// Every part there is. Anything else in the state directory is not saved
/// state.
pub const PARTS: &[&Part] = &[&NAME];

/// A part as it lies in its file.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    format: u32,
    content: Value,
}

/// Why a part could not be read or written.
#[derive(Debug)]
pub enum StateError {
    /// The state directory or the part's file could not be used.
    Io(io::Error),
    /// The part's file is not a part.
    Damaged(&'static str),
    /// The part was written in a format this version cannot read.
    OtherFormat {
        /// The part's name.
        part: &'static str,
        /// The format number in the file.
        format: u32,
    },
}

impl fmt::Display for StateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StateError::Io(e) => write!(f, "the saved state cannot be used: {e}"),
            StateError::Damaged(part) => write!(f, "the saved {part} is damaged"),
            StateError::OtherFormat { part, format } => {
                write!(
                    f,
                    "the saved {part} is in format {format}, which this version cannot read"
                )
            }
        }
    }
}

impl From<io::Error> for StateError {
    fn from(e: io::Error) -> Self {
        StateError::Io(e)
    }
}

/// The saved state in one directory.
#[derive(Debug, Clone)]
pub struct State {
    dir: PathBuf,
}

impl State {
    /// The saved state kept in `dir`. Nothing is read or made yet.
    pub fn at(dir: &Path) -> Self {
        State { dir: dir.into() }
    }

    /// Reads a part: `None` if it has never been saved.
    pub fn read(&self, part: &Part) -> Result<Option<Value>, StateError> {
        let text = match fs::read(self.dir.join(part.name)) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let stored: Stored = serde_json::from_slice(&text).map_err(|_| StateError::Damaged(part.name))?;
        if !part.reads.contains(&stored.format) {
            return Err(StateError::OtherFormat {
                part: part.name,
                format: stored.format,
            });
        }
        Ok(Some(stored.content))
    }

    /// Saves a part, in the format this version writes. It returns when the
    /// part is on the disk. A part that is there in a format this version
    /// cannot read is not written over.
    pub fn write(&self, part: &Part, content: Value) -> Result<(), StateError> {
        match self.read(part) {
            Ok(_) | Err(StateError::Damaged(_)) => {}
            Err(other) => return Err(other),
        }
        fs::create_dir_all(&self.dir)?;
        let stored = Stored {
            format: part.writes,
            content,
        };
        let mut text = serde_json::to_vec(&stored).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        text.push(b'\n');
        let beside = self.dir.join(format!("{}.new", part.name));
        let mut file = File::create(&beside)?;
        file.write_all(&text)?;
        file.sync_all()?;
        fs::rename(&beside, self.dir.join(part.name))?;
        // the rename itself is on the disk only when the directory is
        File::open(&self.dir)?.sync_all()?;
        Ok(())
    }
}

impl State {
    /// Shows that every part can be read and that the directory can be
    /// written, by writing a small file there and taking it away again.
    pub fn usable(&self) -> Result<(), StateError> {
        for part in PARTS {
            self.read(part)?;
        }
        fs::create_dir_all(&self.dir)?;
        let probe = self.dir.join(".written");
        File::create(&probe)?.sync_all()?;
        fs::remove_file(&probe)?;
        Ok(())
    }
}

/// Whether `name` can be a box's name: 1 to 63 of a to z, 0 to 9 and `-`,
/// not beginning or ending with `-`. That is what a name on a network
/// may be.
pub fn is_a_box_name(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("state-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn a_part_never_saved_is_none_and_a_saved_one_comes_back() {
        let dir = scratch("round");
        let state = State::at(&dir);
        assert!(state.read(&NAME).unwrap().is_none());
        state.write(&NAME, json!("front-desk")).unwrap();
        assert_eq!(state.read(&NAME).unwrap(), Some(json!("front-desk")));
        assert_eq!(
            fs::read(dir.join("name")).unwrap(),
            b"{\"format\":1,\"content\":\"front-desk\"}\n"
        );
        assert!(!dir.join("name.new").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_write_that_stopped_before_the_rename_changes_nothing() {
        let dir = scratch("cut");
        let state = State::at(&dir);
        state.write(&NAME, json!("old")).unwrap();
        fs::write(dir.join("name.new"), b"{\"format\":1,\"cont").unwrap();
        assert_eq!(state.read(&NAME).unwrap(), Some(json!("old")));
        state.write(&NAME, json!("new")).unwrap();
        assert_eq!(state.read(&NAME).unwrap(), Some(json!("new")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_part_in_a_format_this_version_cannot_read_is_left_as_it_is() {
        let dir = scratch("newer");
        fs::create_dir_all(&dir).unwrap();
        let newer = b"{\"format\":2,\"content\":{\"name\":\"x\"}}\n";
        fs::write(dir.join("name"), newer).unwrap();
        let state = State::at(&dir);
        assert!(matches!(
            state.read(&NAME),
            Err(StateError::OtherFormat {
                part: "name",
                format: 2
            })
        ));
        assert!(matches!(
            state.write(&NAME, json!("mine")),
            Err(StateError::OtherFormat { .. })
        ));
        assert_eq!(fs::read(dir.join("name")).unwrap(), newer);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn usable_means_every_part_reads_and_the_directory_takes_a_file() {
        let dir = scratch("usable");
        let state = State::at(&dir);
        state.usable().unwrap();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "the probe was left behind");
        fs::write(dir.join("name"), b"noise").unwrap();
        assert!(matches!(state.usable(), Err(StateError::Damaged("name"))));
        fs::remove_dir_all(&dir).unwrap();
        fs::write(&dir, b"a file where the directory should be").unwrap();
        assert!(matches!(state.usable(), Err(StateError::Io(_))));
        fs::remove_file(dir).unwrap();
    }

    #[test]
    fn a_damaged_part_is_said_to_be_damaged_and_can_be_saved_again() {
        let dir = scratch("damaged");
        fs::create_dir_all(&dir).unwrap();
        let state = State::at(&dir);
        for bad in [
            &b"not json"[..],
            b"",
            b"{\"format\":1}",
            b"{\"format\":1,\"content\":1,\"more\":2}",
        ] {
            fs::write(dir.join("name"), bad).unwrap();
            assert!(matches!(state.read(&NAME), Err(StateError::Damaged("name"))));
        }
        state.write(&NAME, json!("again")).unwrap();
        assert_eq!(state.read(&NAME).unwrap(), Some(json!("again")));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn every_part_reads_the_format_it_writes_and_has_its_own_name() {
        for (place, part) in PARTS.iter().enumerate() {
            assert!(part.reads.contains(&part.writes), "{}", part.name);
            assert!(PARTS[..place].iter().all(|other| other.name != part.name));
        }
    }

    #[test]
    fn a_box_name_is_a_name_a_network_takes() {
        for good in ["a", "front-desk", "box2", &"a".repeat(63)] {
            assert!(is_a_box_name(good), "{good}");
        }
        for bad in ["", "-a", "a-", "Front", "a b", "a.b", "a_b", "é", &"a".repeat(64)] {
            assert!(!is_a_box_name(bad), "{bad}");
        }
    }
}
