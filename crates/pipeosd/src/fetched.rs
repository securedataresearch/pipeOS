//! The programs a box fetches for itself (#578): pipeOS ships neither Claude
//! Code nor pipe, so the box fetches each when an Owner turns it on: the
//! assistant, and the board the boxes of a team talk on.
//!
//! The fetching is done by the dashboard's user, who is not root and reads
//! what strangers send (`crates/pipeos/src/fetched.rs`). It leaves the
//! file in `incoming`, and says which version it is and what checksum the
//! publisher gives for it. This side takes the file in only if it has that
//! checksum, and keeps it where only root can change it and every job can
//! run it. For Claude Code, and the same for pipe under `board/`:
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
use door::Program;

/// The folder on the data volume.
pub fn folder(data: &Path, program: Program) -> PathBuf {
    data.join(program.folder())
}

/// Where the dashboard's user leaves what it fetched.
pub fn incoming(data: &Path, program: Program) -> PathBuf {
    folder(data, program).join("incoming")
}

/// The version of the program the box has, if it has one.
pub fn version(data: &Path, program: Program) -> Option<String> {
    let dir = folder(data, program);
    let version = fs::read_to_string(dir.join("current")).ok()?;
    let version = version.trim();
    (is_a_version(version) && dir.join(format!("{}-{version}", program.file())).is_file()).then(|| version.into())
}

/// Numbers and dots, as `2.1.354`: it becomes part of a file's name.
fn is_a_version(text: &str) -> bool {
    (1..=32).contains(&text.len())
        && text.starts_with(|c: char| c.is_ascii_digit())
        && text.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// The digest a publisher gives for its program: Anthropic a SHA-256, pipe
/// a BLAKE3.
enum Sum {
    Sha256(crypto::Sha256),
    Blake3(Box<crypto::Blake3>),
}

impl Sum {
    fn of(program: Program) -> Self {
        match program {
            Program::Claude => Sum::Sha256(crypto::Sha256::new()),
            Program::Pipe => Sum::Blake3(Box::new(crypto::Blake3::new())),
        }
    }

    fn update(&mut self, piece: &[u8]) {
        match self {
            Sum::Sha256(sum) => sum.update(piece),
            Sum::Blake3(sum) => sum.update(piece),
        }
    }

    fn finish(self) -> String {
        match self {
            Sum::Sha256(sum) => hex(&sum.finish()),
            Sum::Blake3(sum) => hex(&sum.finish()),
        }
    }
}

/// Takes in the file in `incoming` as this version, if it has this
/// checksum, in hexadecimal. The program the box had stays until the new
/// one is whole, and is kept beside it after.
pub fn keep(data: &Path, program: Program, version: &str, checksum: &str) -> Result<(), String> {
    let (file, called) = (program.file(), program.called());
    if !is_a_version(version) {
        return Err(format!("that is not a version of {called}"));
    }
    let dir = folder(data, program);
    let from = incoming(data, program).join(file);
    let failed = |e: io::Error| format!("{called} was not kept: {e}");
    let making = dir.join(format!(".new-{file}"));
    let take = || -> io::Result<String> {
        // the file itself, not something its name was pointed at meanwhile
        let mut fetched = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&from)?;
        if !fetched.metadata()?.is_file() {
            return Err(io::Error::other("what was fetched is not a file"));
        }
        let _ = fs::remove_file(&making);
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o755)
            .open(&making)?;
        let mut sum = Sum::of(program);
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
        Ok(sum.finish())
    };
    let have = take().map_err(failed)?;
    let _ = fs::remove_file(&from);
    if !have.eq_ignore_ascii_case(checksum) {
        let _ = fs::remove_file(&making);
        return Err(format!(
            "what was fetched is not the program {} published: nothing was changed",
            program.by()
        ));
    }
    let before = self::version(data, program);
    let put = || -> io::Result<()> {
        let name = format!("{file}-{version}");
        fs::rename(&making, dir.join(&name))?;
        let link = dir.join(".new-link");
        let _ = fs::remove_file(&link);
        symlink(&name, &link)?;
        fs::rename(&link, dir.join(file))?;
        let current = dir.join(".new-current");
        fs::write(&current, format!("{version}\n"))?;
        File::open(&current)?.sync_all()?;
        fs::rename(&current, dir.join("current"))?;
        File::open(&dir)?.sync_all()
    };
    put().map_err(failed)?;
    // the one before stays, and nothing older
    let versions = format!("{file}-");
    for entry in fs::read_dir(&dir).map_err(failed)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(of) = name.strip_prefix(&versions) else {
            continue;
        };
        if of != version && Some(of) != before.as_deref() {
            let _ = fs::remove_file(entry.path());
        }
    }
    eprintln!("pipeosd: {called} is {version} now");
    Ok(())
}

/// Turns it off: the box has no program of it any more.
pub fn remove(data: &Path, program: Program) -> Result<(), String> {
    let (file, versions) = (program.file(), format!("{}-", program.file()));
    let failed = |e: io::Error| format!("{} was not removed: {e}", program.called());
    for entry in fs::read_dir(folder(data, program)).map_err(failed)?.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name == "current" || name == file || name.starts_with(&versions) {
            fs::remove_file(entry.path()).map_err(failed)?;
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

    const CLAUDE: Program = Program::Claude;

    fn a_box(name: &str) -> PathBuf {
        let data = std::env::temp_dir().join(format!("pipeos-fetched-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        for program in Program::ALL {
            fs::create_dir_all(incoming(&data, program)).unwrap();
        }
        data
    }

    fn fetched(data: &Path, program: &str) -> String {
        fs::write(incoming(data, CLAUDE).join("claude"), program).unwrap();
        hex(&crypto::sha256(program.as_bytes()))
    }

    #[test]
    fn a_program_is_kept_only_with_its_checksum_and_the_one_before_stays() {
        let data = a_box("kept");
        let dir = folder(&data, CLAUDE);
        assert_eq!(version(&data, CLAUDE), None);
        let first = fetched(&data, "one");
        keep(&data, CLAUDE, "1.0.0", &first).unwrap();
        assert_eq!(version(&data, CLAUDE).as_deref(), Some("1.0.0"));
        assert_eq!(fs::read_to_string(dir.join("claude")).unwrap(), "one");
        assert!(!incoming(&data, CLAUDE).join("claude").exists());

        // another program under the first one's checksum
        fetched(&data, "not what was published");
        let refused = keep(&data, CLAUDE, "2.0.0", &first).unwrap_err();
        assert!(refused.contains("nothing was changed"), "{refused}");
        assert_eq!(version(&data, CLAUDE).as_deref(), Some("1.0.0"));
        assert_eq!(fs::read_to_string(dir.join("claude")).unwrap(), "one");

        // a name that leads elsewhere is not followed
        symlink(dir.join("current"), incoming(&data, CLAUDE).join("claude")).unwrap();
        assert!(keep(&data, CLAUDE, "2.0.0", &first).is_err());
        let _ = fs::remove_file(incoming(&data, CLAUDE).join("claude"));
        assert!(keep(&data, CLAUDE, "../2", &first).is_err());

        for (number, program) in [("2.0.0", "two"), ("3.0.0", "three")] {
            let sum = fetched(&data, program);
            keep(&data, CLAUDE, number, &sum).unwrap();
        }
        assert_eq!(fs::read_to_string(dir.join("claude")).unwrap(), "three");
        assert!(dir.join("claude-2.0.0").exists(), "the one before is kept");
        assert!(!dir.join("claude-1.0.0").exists());
        assert_eq!(owner_of(&dir.join("claude-3.0.0")), owner_of(&data));

        // pipe is taken by the digest pipe publishes, a BLAKE3, and by no other
        fs::write(incoming(&data, Program::Pipe).join("pipe"), "abc").unwrap();
        let sha = hex(&crypto::sha256(b"abc"));
        assert!(keep(&data, Program::Pipe, "0.42.36", &sha).is_err());
        fs::write(incoming(&data, Program::Pipe).join("pipe"), "abc").unwrap();
        let blake3 = "6437b3ac38465133ffb63b75273a8db548c558465d79db03fd359c6cd5bd9d85";
        keep(&data, Program::Pipe, "0.42.36", blake3).unwrap();
        assert_eq!(version(&data, Program::Pipe).as_deref(), Some("0.42.36"));
        assert_eq!(version(&data, CLAUDE).as_deref(), Some("3.0.0"), "each by itself");

        remove(&data, CLAUDE).unwrap();
        assert_eq!(version(&data, CLAUDE), None);
        assert!(!dir.join("claude").exists());
        assert_eq!(version(&data, Program::Pipe).as_deref(), Some("0.42.36"));
        fs::remove_dir_all(data).unwrap();
    }
}
