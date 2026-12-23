//! Build tools (#440): a C compiler, `make` and Rust, which a box fetches
//! when an Owner turns them on, so that its assistant can build and test a
//! program, pipeOS's own among them.
//!
//! The image carries no compiler. It carries a list
//! (`image/build-tools.lock`): each file's SHA-256 and where it is fetched
//! from. The dashboard's user fetches them, as it does the assistant's
//! program (`fetched.rs`), and leaves them in `incoming`. This side reads
//! the list itself, takes each file in only with the checksum the list
//! gives, and takes all of them or none. So what a job then runs as a
//! compiler is what this version of pipeOS named, whatever the sites or
//! the dashboard's user sent.
//!
//! ```text
//! build-tools/          root's, read by all
//!   incoming/           the dashboard's alone: what was just fetched
//!   tools/bin/          cc, make, cargo, rustc: what a job's PATH gets
//!   tools/root/         Alpine's packages, unpacked, never installed
//!   tools/rust/         Rust
//! ```

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crypto::password::hex;

/// The list, in the image.
pub const LIST_IN_THE_IMAGE: &str = "/usr/share/pipeos/build-tools.lock";

/// Unpacks what was taken in and writes the programs a job starts.
const SET_OUT: &str = include_str!("tools-set-out.sh");

/// The folder on the data volume.
pub fn folder(data: &Path) -> PathBuf {
    data.join("build-tools")
}

/// Where the dashboard's user leaves what it fetched.
pub fn incoming(data: &Path) -> PathBuf {
    folder(data).join("incoming")
}

/// What a job's `PATH` gets, if the box has its build tools.
pub fn bin(data: &Path) -> Option<PathBuf> {
    let bin = folder(data).join("tools/bin");
    bin.join("cc").is_file().then_some(bin)
}

/// A file of the list: its SHA-256 in hexadecimal, and its address.
pub struct Listed {
    checksum: String,
    pub from: String,
}

impl Listed {
    /// The file's name: the end of its address.
    fn name(&self) -> &str {
        self.from.rsplit('/').next().unwrap_or_default()
    }
}

/// Reads the list: a checksum, two spaces and an address on each line, as
/// `scripts/fetch-packages` reads the lists of a build.
pub fn listed(list: &Path) -> Result<Vec<Listed>, String> {
    let text = fs::read_to_string(list).map_err(|_| "this version of pipeOS has no list of build tools".to_string())?;
    let mut all = Vec::new();
    for line in text.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let one = line.split_once("  ").map(|(checksum, from)| Listed {
            checksum: checksum.into(),
            from: from.into(),
        });
        match one {
            Some(one)
                if one.checksum.len() == 64
                    && one.checksum.bytes().all(|b| b.is_ascii_hexdigit())
                    && (one.name().ends_with(".apk") || one.name().ends_with(".tar.xz"))
                    && !one.name().starts_with('.')
                    && one
                        .name()
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b)) =>
            {
                all.push(one);
            }
            _ => return Err("the list of build tools has a line that is not a checksum and an address".into()),
        }
    }
    if all.is_empty() {
        return Err("the list of build tools names nothing".into());
    }
    Ok(all)
}

/// Copies the fetched file to where only root writes, and gives the
/// checksum of what was copied: the copy is what is unpacked, so nobody can
/// change it between the two.
fn take(from: &Path, to: &Path) -> io::Result<String> {
    // the file itself, not something its name was pointed at meanwhile
    let mut fetched = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(from)?;
    if !fetched.metadata()?.is_file() {
        return Err(io::Error::other("what was fetched is not a file"));
    }
    let mut copy = OpenOptions::new().write(true).create_new(true).mode(0o600).open(to)?;
    let mut sum = crypto::Sha256::new();
    let mut piece = vec![0; 1024 * 1024];
    loop {
        let n = fetched.read(&mut piece)?;
        if n == 0 {
            break;
        }
        sum.update(&piece[..n]);
        copy.write_all(&piece[..n])?;
    }
    Ok(hex(&sum.finish()))
}

/// Takes in the files in `incoming`, if every file of the list is there
/// with its checksum, and sets the tools out. The tools the box had stay
/// until the new ones are whole.
pub fn keep(data: &Path, list: &Path) -> Result<(), String> {
    let listed = listed(list)?;
    let (dir, incoming) = (folder(data), incoming(data));
    let (new, tools) = (dir.join(".new"), dir.join("tools"));
    let packed = new.join("packed");
    let clear = |what: &Path| match fs::remove_dir_all(what) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("the build tools were not kept: {e}")),
        _ => Ok(()),
    };
    let room = |e: io::Error| {
        if e.raw_os_error() == Some(libc::ENOSPC) {
            "the build tools were not kept: there is no room left on the data volume".to_string()
        } else {
            format!("the build tools were not kept: {e}")
        }
    };
    clear(&new)?;
    fs::create_dir_all(&packed).map_err(room)?;
    let done = (|| {
        for one in &listed {
            let have = take(&incoming.join(one.name()), &packed.join(one.name())).map_err(|e| {
                if e.kind() == io::ErrorKind::NotFound {
                    format!("{} was not fetched: nothing was changed", one.name())
                } else {
                    room(e)
                }
            })?;
            if !have.eq_ignore_ascii_case(&one.checksum) {
                return Err(format!(
                    "{} is not the file this version of pipeOS names: nothing was changed",
                    one.name()
                ));
            }
        }
        let ran = Command::new("sh")
            .args(["-c", SET_OUT, "set-out"])
            .args([&packed, &new, &tools])
            .env_clear()
            .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
            .map_err(|e| format!("the build tools were not set out: {e}"))?;
        if !ran.status.success() {
            let said = String::from_utf8_lossy(&ran.stderr);
            if said.contains("No space left") {
                return Err("the build tools were not kept: there is no room left on the data volume".into());
            }
            let why = said.lines().last().unwrap_or("the unpacking failed").trim().to_string();
            return Err(format!("the build tools were not set out: {why}"));
        }
        clear(&packed)?;
        let old = dir.join(".old");
        clear(&old)?;
        if tools.exists() {
            fs::rename(&tools, &old).map_err(room)?;
        }
        fs::rename(&new, &tools).map_err(room)?;
        clear(&old)
    })();
    for one in &listed {
        let _ = fs::remove_file(incoming.join(one.name()));
    }
    if done.is_err() {
        let _ = fs::remove_dir_all(&new);
    } else {
        eprintln!("pipeosd: the build tools are on: {} files of the list", listed.len());
    }
    done
}

/// Turns them off: the box has no build tools any more.
pub fn remove(data: &Path) -> Result<(), String> {
    match fs::remove_dir_all(folder(data).join("tools")) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("the build tools were not removed: {e}")),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_are_kept_only_when_every_file_is_the_one_the_list_names() {
        let data = std::env::temp_dir().join(format!("pipeos-tools-{}", std::process::id()));
        let _ = fs::remove_dir_all(&data);
        fs::create_dir_all(incoming(&data)).unwrap();
        let list = data.join("list");
        let sum = |text: &str| hex(&crypto::sha256(text.as_bytes()));
        fs::write(
            &list,
            format!(
                "# a list\n{}  https://a.example/x/one-1.apk\n{}  https://b.example/two-2.apk\n",
                sum("one"),
                sum("two")
            ),
        )
        .unwrap();
        assert_eq!(listed(&list).unwrap()[1].from, "https://b.example/two-2.apk");

        // one of the two is missing, then one is another file
        fs::write(incoming(&data).join("one-1.apk"), "one").unwrap();
        let refused = keep(&data, &list).unwrap_err();
        assert!(refused.contains("two-2.apk was not fetched"), "{refused}");
        fs::write(incoming(&data).join("one-1.apk"), "one").unwrap();
        fs::write(incoming(&data).join("two-2.apk"), "not two").unwrap();
        let refused = keep(&data, &list).unwrap_err();
        assert!(refused.contains("two-2.apk is not the file"), "{refused}");
        assert_eq!(bin(&data), None);
        assert!(!folder(&data).join(".new").exists(), "nothing is left half done");
        assert!(!incoming(&data).join("one-1.apk").exists());

        // a line that names a file outside the folder is not a list
        fs::write(&list, format!("{}  https://a.example/..\n", sum("one"))).unwrap();
        assert!(listed(&list).is_err());
        fs::remove_dir_all(data).unwrap();
    }
}
