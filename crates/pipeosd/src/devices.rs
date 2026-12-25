//! The devices a private message may come from (#440). A device at pipe has
//! a key of its own, and a private message carries it. A message is work for
//! the resident only when an Owner said yes to its key; the name on it is
//! not enough, and neither is what pipe thinks of it.
//!
//! What an Owner said is kept here, where no job writes. The resident's job
//! says which keys it holds messages for, in a file of its own that is read
//! as any job's file is: not followed, not waited for, and only what is a
//! name and a key is taken from it. What it is told back is in `asked`, a
//! folder of root's beside its files.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt, chown};
use std::path::{Path, PathBuf};

use door::{DeviceSay, PipeDevice};

use crate::jobs;
use crate::resident::JOB;

/// The most keys that wait for an Owner at once.
const MOST_WAITING: usize = 20;
/// The most of the job's list that is read.
const MOST_READ: u64 = 16 * 1024;

fn kept_in(state_dir: &Path) -> PathBuf {
    state_dir.join("pipe-devices")
}

/// What an Owner said of each key: the name it came with, and yes or no.
type Said = BTreeMap<String, (String, bool)>;

fn a_key(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn a_name(text: &str) -> bool {
    (1..=64).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// Lines of `WORD KEY NAME`, or `KEY NAME` with no word; what is not that is
/// left out.
fn said(state_dir: &Path) -> Said {
    let text = fs::read_to_string(kept_in(state_dir)).unwrap_or_default();
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split(' ');
            let (word, key, name) = (parts.next()?, parts.next()?, parts.next()?);
            let yes = match word {
                "yes" => true,
                "no" => false,
                _ => return None,
            };
            (a_key(key) && a_name(name)).then(|| (key.to_string(), (name.to_string(), yes)))
        })
        .collect()
}

fn read_plain(path: &Path) -> io::Result<String> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    let mut bytes = Vec::new();
    file.take(MOST_READ).read_to_end(&mut bytes)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

/// The keys the resident holds a message for that no Owner has spoken of.
fn waiting(data: &Path, said: &Said) -> Vec<PipeDevice> {
    let at = data.join("jobs").join(JOB).join("files/devices-waiting");
    let mut found: Vec<PipeDevice> = Vec::new();
    for line in read_plain(&at).unwrap_or_default().lines() {
        let Some((key, name)) = line.split_once(' ') else {
            continue;
        };
        let new = a_key(key) && a_name(name) && !said.contains_key(key) && !found.iter().any(|one| one.key == key);
        if new && found.len() < MOST_WAITING {
            found.push(PipeDevice {
                name: name.into(),
                key: key.into(),
            });
        }
    }
    found
}

/// The keys that wait, those an Owner said yes to, and those said no to.
pub fn list(data: &Path, state_dir: &Path) -> (Vec<PipeDevice>, Vec<PipeDevice>, Vec<PipeDevice>) {
    let said = said(state_dir);
    let of = |wanted: bool| {
        said.iter()
            .filter(|(_, (_, yes))| *yes == wanted)
            .map(|(key, (name, _))| PipeDevice {
                name: name.clone(),
                key: key.clone(),
            })
            .collect()
    };
    (waiting(data, &said), of(true), of(false))
}

/// An Owner's word on a key: yes or no to one that waits, or forget one that
/// was spoken of, which is asked about again if it writes again.
pub fn set(data: &Path, state_dir: &Path, key: &str, say: DeviceSay) -> Result<(), String> {
    let mut all = said(state_dir);
    if say == DeviceSay::Forget {
        all.remove(key);
    } else {
        // only what was shown: nobody says yes to a key that was typed
        let Some(device) = waiting(data, &all).into_iter().find(|one| one.key == key) else {
            return Err("that device is not waiting any more".into());
        };
        all.insert(device.key, (device.name, say == DeviceSay::Yes));
    }
    let text: String = all
        .iter()
        .map(|(key, (name, yes))| format!("{} {key} {name}\n", if *yes { "yes" } else { "no" }))
        .collect();
    let at = kept_in(state_dir);
    let beside = at.with_extension("new");
    fs::write(&beside, text)
        .and_then(|()| fs::rename(&beside, &at))
        .map_err(|e| format!("that was not kept: {e}"))?;
    tell(data, state_dir);
    Ok(())
}

/// Tells the resident's job what was said, if there is such a job.
pub fn tell(data: &Path, state_dir: &Path) {
    let Ok(user) = jobs::user(data, JOB) else {
        return;
    };
    let folder = data.join("jobs").join(JOB).join("asked");
    let text: String = said(state_dir)
        .iter()
        .map(|(key, (_, yes))| format!("{} {key}\n", if *yes { "yes" } else { "no" }))
        .collect();
    let at = folder.join("devices");
    if fs::read_to_string(&at).is_ok_and(|kept| kept == text) {
        return;
    }
    let beside = folder.join("devices.new");
    let write = || {
        jobs::directory(&folder, 0, user, 0o750)?;
        fs::write(&beside, &text)?;
        chown(&beside, Some(0), Some(user))?;
        fs::set_permissions(&beside, fs::Permissions::from_mode(0o640))?;
        fs::rename(&beside, &at)
    };
    if let Err(why) = write() {
        eprintln!("pipeosd: the resident is not told which devices an Owner said yes to: {why}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_key_that_waits_is_said_yes_to_and_only_a_name_and_a_key_are_taken_from_the_job() {
        let data = std::env::temp_dir().join(format!("pipeosd-devices-{}", std::process::id()));
        let files = data.join("jobs").join(JOB).join("files");
        fs::create_dir_all(&files).unwrap();
        let (one, two) = ("a".repeat(64), "b".repeat(64));
        let waits = files.join("devices-waiting");
        fs::write(&waits, format!("{one} sam\n{one} sam\nshort sam\n{two} <b>\n")).unwrap();
        assert_eq!(list(&data, &data).0.len(), 1);
        assert!(set(&data, &data, &two, DeviceSay::Yes).is_err());
        set(&data, &data, &one, DeviceSay::Yes).unwrap();
        let (waiting, yes, no) = list(&data, &data);
        assert_eq!((waiting.len(), yes.len(), no.len()), (0, 1, 0));
        set(&data, &data, &one, DeviceSay::Forget).unwrap();
        set(&data, &data, &one, DeviceSay::No).unwrap();
        assert_eq!(list(&data, &data).2.len(), 1);
        // a link to another file is not followed
        set(&data, &data, &one, DeviceSay::Forget).unwrap();
        fs::write(data.join("elsewhere"), format!("{two} sam\n")).unwrap();
        fs::remove_file(&waits).unwrap();
        std::os::unix::fs::symlink(data.join("elsewhere"), &waits).unwrap();
        assert!(list(&data, &data).0.is_empty());
        fs::remove_dir_all(&data).unwrap();
    }
}
