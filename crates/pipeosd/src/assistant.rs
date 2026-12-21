//! The assistant's program on the box (#578): pipeOS ships nothing of
//! Anthropic's, so the box fetches Claude Code itself when an Owner turns
//! the assistant on.
//!
//! The fetching is done by the dashboard's user, who is not root and reads
//! what strangers send (`crates/pipeos/src/assistant.rs`). It leaves the
//! file in `incoming`, and says which version it is and what checksum
//! Anthropic gives for it. This side takes the file in only if it has that
//! checksum, and keeps it where only root can change it and every job can
//! run it:
//!
//! ```text
//! assistant/            root's, read by all
//!   incoming/           the dashboard's alone: what was just fetched
//!   claude-VERSION      the program; the one before is kept beside it
//!   claude              a link to the one in use
//!   current             its version, one line
//! ```

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, symlink};
use std::path::{Path, PathBuf};

use crypto::password::hex;

/// The folder on the data volume.
pub fn folder(data: &Path) -> PathBuf {
    data.join("assistant")
}

/// Where the dashboard's user leaves what it fetched.
pub fn incoming(data: &Path) -> PathBuf {
    folder(data).join("incoming")
}

/// The version of the program the box has, if it has one.
pub fn version(data: &Path) -> Option<String> {
    let version = fs::read_to_string(folder(data).join("current")).ok()?;
    let version = version.trim();
    (is_a_version(version) && folder(data).join(format!("claude-{version}")).is_file()).then(|| version.into())
}

/// Numbers and dots, as `2.1.354`: it becomes part of a file's name.
fn is_a_version(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text.starts_with(|c: char| c.is_ascii_digit())
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// Takes in the file in `incoming` as this version, if it has this
/// checksum (SHA-256, in hexadecimal). The program the box had stays until
/// the new one is whole, and is kept beside it after.
pub fn keep(data: &Path, version: &str, checksum: &str) -> Result<(), String> {
    if !is_a_version(version) {
        return Err("that is not a version of the assistant".into());
    }
    let dir = folder(data);
    let from = incoming(data).join("claude");
    let failed = |e: io::Error| format!("the assistant's program was not kept: {e}");
    let take = || -> io::Result<String> {
        // the file itself, not something its name was pointed at meanwhile
        let mut fetched = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&from)?;
        if !fetched.metadata()?.is_file() {
            return Err(io::Error::other("what was fetched is not a file"));
        }
        let making = dir.join(".new-claude");
        let _ = fs::remove_file(&making);
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(&making)?;
        let mut sum = crypto::Sha256::new();
        let mut piece = vec![0; 1024 * 1024];
        loop {
            let n = fetched.read(&mut piece)?;
            if n == 0 {
                break;
            }
            sum.update(&piece[..n]);
            to.write_all(&piece[..n])?;
        }
        to.sync_all()?;
        Ok(hex(&sum.finish()))
    };
    let have = take().map_err(failed)?;
    let _ = fs::remove_file(&from);
    let making = dir.join(".new-claude");
    if !have.eq_ignore_ascii_case(checksum) {
        let _ = fs::remove_file(&making);
        return Err("what was fetched is not the program Anthropic published: nothing was changed".into());
    }
    let before = self::version(data);
    let put = || -> io::Result<()> {
        let name = format!("claude-{version}");
        fs::rename(&making, dir.join(&name))?;
        let link = dir.join(".new-link");
        let _ = fs::remove_file(&link);
        symlink(&name, &link)?;
        fs::rename(&link, dir.join("claude"))?;
        let current = dir.join(".new-current");
        fs::write(&current, format!("{version}\n"))?;
        File::open(&current)?.sync_all()?;
        fs::rename(&current, dir.join("current"))?;
        File::open(&dir)?.sync_all()
    };
    put().map_err(failed)?;
    // the one before stays, and nothing older
    for entry in fs::read_dir(&dir).map_err(failed)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(of) = name.strip_prefix("claude-") else {
            continue;
        };
        if of != version && Some(of) != before.as_deref() {
            let _ = fs::remove_file(entry.path());
        }
    }
    eprintln!("pipeosd: the assistant's program is {version} now");
    Ok(())
}

/// Turns the assistant off: the box has no program of it any more.
pub fn remove(data: &Path) -> Result<(), String> {
    let dir = folder(data);
    let entries = fs::read_dir(&dir).map_err(|e| format!("the assistant's program was not removed: {e}"))?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "current" || name == "claude" || name.starts_with("claude-") {
            fs::remove_file(entry.path()).map_err(|e| format!("the assistant's program was not removed: {e}"))?;
        }
    }
    Ok(())
}

/// Whether root owns everything a job would run here.
#[cfg(test)]
fn owner_of(path: &Path) -> u32 {
    use std::os::unix::fs::MetadataExt;
    fs::symlink_metadata(path).map(|about| about.uid()).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a_box(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("pipeos-assistant-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(incoming(&data)).unwrap();
        data
    }

    fn fetched(data: &Path, program: &str) -> String {
        fs::write(incoming(data).join("claude"), program).unwrap();
        hex(&crypto::sha256(program.as_bytes()))
    }

    #[test]
    fn a_program_is_kept_only_with_its_checksum_and_the_one_before_stays() {
        let data = a_box("kept");
        assert_eq!(version(&data), None);
        let first = fetched(&data, "one");
        keep(&data, "1.0.0", &first).unwrap();
        assert_eq!(version(&data).as_deref(), Some("1.0.0"));
        assert_eq!(fs::read_to_string(folder(&data).join("claude")).unwrap(), "one");
        assert!(!incoming(&data).join("claude").exists());

        // another program under the first one's checksum
        fetched(&data, "not what was published");
        let refused = keep(&data, "2.0.0", &first).unwrap_err();
        assert!(refused.contains("nothing was changed"), "{refused}");
        assert_eq!(version(&data).as_deref(), Some("1.0.0"));
        assert_eq!(fs::read_to_string(folder(&data).join("claude")).unwrap(), "one");

        // a name that leads elsewhere is not followed
        symlink(folder(&data).join("current"), incoming(&data).join("claude")).unwrap();
        assert!(keep(&data, "2.0.0", &first).is_err());
        let _ = fs::remove_file(incoming(&data).join("claude"));
        assert!(keep(&data, "../2", &first).is_err());

        for (number, program) in [("2.0.0", "two"), ("3.0.0", "three")] {
            let sum = fetched(&data, program);
            keep(&data, number, &sum).unwrap();
        }
        assert_eq!(fs::read_to_string(folder(&data).join("claude")).unwrap(), "three");
        assert!(folder(&data).join("claude-2.0.0").exists(), "the one before is kept");
        assert!(!folder(&data).join("claude-1.0.0").exists());
        assert_eq!(owner_of(&folder(&data).join("claude-3.0.0")), owner_of(&data));

        remove(&data).unwrap();
        assert_eq!(version(&data), None);
        assert!(!folder(&data).join("claude").exists());
        fs::remove_dir_all(data).unwrap();
    }
}
