//! What is new in a release, in words for the person who decides whether to
//! install it (#432).
//!
//! The words are written in `changes/VERSION` of the tagged commit, made into
//! `pipeos-VERSION.words` when the release is built, and signed with the
//! release keys as the image is, for a purpose of their own. They are a file
//! beside the version list and no part of it, so that a box that knows
//! nothing of them reads the list as before. A box that finds none says only
//! the version.
//!
//! ```text
//! {"format":1,"version":"2027.04","changes":["…","…"]}
//! ```
//!
//! They are text, and are shown as text.

use serde::{Deserialize, Serialize};

use crate::Version;

/// The format number this code reads.
const FORMAT: u32 = 1;

/// The most lines, and the most characters in one.
const MOST_LINES: usize = 5;
const LONGEST_LINE: usize = 100;

/// The words of one release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Words {
    /// The release they are about.
    pub version: Version,
    /// What changes, one line each.
    pub changes: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Written {
    format: u32,
    version: String,
    changes: Vec<String>,
}

/// The name of the words' file for `version`.
#[must_use]
pub fn file_name(version: Version) -> String {
    format!("pipeos-{version}.words")
}

impl Words {
    /// The words as a person writes them: a line each, and an empty line is
    /// none.
    ///
    /// # Errors
    ///
    /// When there is no line, more than five, one that is longer than 100
    /// characters or one with a character that is not for reading.
    pub fn from_lines(version: Version, text: &str) -> Result<Self, String> {
        let changes = text.lines().map(str::trim).filter(|line| !line.is_empty());
        Self::checked(version, changes.map(String::from).collect())
    }

    /// Reads the file.
    ///
    /// # Errors
    ///
    /// When it is not one, or its lines are not ones `from_lines` takes.
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let written: Written = serde_json::from_slice(bytes).map_err(|e| format!("not a release's words: {e}"))?;
        if written.format != FORMAT {
            return Err("not a release's words: its format number is not one this version reads".into());
        }
        let version = written.version.parse::<Version>().map_err(|e| e.to_string())?;
        Self::checked(version, written.changes)
    }

    fn checked(version: Version, changes: Vec<String>) -> Result<Self, String> {
        if changes.is_empty() || changes.len() > MOST_LINES {
            return Err(format!("what is new is said in 1 to {MOST_LINES} lines"));
        }
        let bad = |line: &String| line.chars().count() > LONGEST_LINE || line.chars().any(char::is_control);
        if changes.iter().any(|line| line.is_empty() || bad(line)) {
            return Err(format!(
                "a line of what is new is plain text of at most {LONGEST_LINE} characters"
            ));
        }
        Ok(Words { version, changes })
    }

    /// The file as [`Words::parse`] reads it.
    ///
    /// # Errors
    ///
    /// When it cannot be written as JSON, which nothing in it can cause.
    pub fn write(&self) -> Result<String, String> {
        let written = Written {
            format: FORMAT,
            version: self.version.to_string(),
            changes: self.changes.clone(),
        };
        serde_json::to_string(&written)
            .map(|line| line + "\n")
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_most_five_short_lines_are_what_is_new() {
        let version: Version = "2027.04".parse().unwrap();
        let words = Words::from_lines(version, "One.\n\n  Two.  \n").unwrap();
        assert_eq!(words.changes, ["One.", "Two."]);
        assert_eq!(Words::parse(words.write().unwrap().as_bytes()).unwrap(), words);
        let long = "x".repeat(101);
        for text in ["", "\n \n", "1\n2\n3\n4\n5\n6\n", &long, "a\u{7}b"] {
            assert!(Words::from_lines(version, text).is_err(), "{text:?}");
        }
    }
}
