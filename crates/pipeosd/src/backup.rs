//! A backup of the box on a USB drive, and a new box brought back from one
//! (#243).
//!
//! The drive is given over to backups whole, as a stick is given over to
//! pipeOS: nothing on it is read as a file system, so a drive somebody
//! prepared cannot trick the box by what it holds. It keeps two backups in
//! two halves, and a new one is written over the older, so that a backup
//! that fails half-way leaves the last good one alone.
//!
//! ```text
//! 1 MB                 nothing
//! each half:
//!   4096 bytes         the head: who, when, how long, and a mark that only
//!                      the key could have made. Written last.
//!   the rest           pieces of at most 1 MB, each sealed, each with its
//!                      length before it
//! ```
//!
//! What is sealed is the named parts of the saved state and, of the data volume, the jobs,
//! what they left, the office's files and the bin: each file and folder
//! with its owner and mode. The key is worked out from the recovery code
//! when a code is made, and kept in the vault. The code itself is not kept,
//! so a box that had its code before this was built has no key until a new
//! code is made.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt, chown};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crypto::password::{hex, unhex};
use crypto::same_bytes;
use crypto::sealed::{self, Key, LONGER, Pieces};
use door::When;
use serde::{Deserialize, Serialize};

use crate::state::{self, State};
use crate::when;

const MB: u64 = 1024 * 1024;

/// How much is sealed at once.
const PIECE: usize = 1024 * 1024;

/// The room the head has.
const HEAD: u64 = 4096;

const FIRST_LINE: &str = "pipeOS backup 1";

/// What of the data volume is backed up. Of the vault only the keys an
/// Owner typed in for jobs ([`typed_key`]): the key for backups comes from
/// the recovery code. The dashboard's certificate key is made again.
const OF_DATA: [&str; 4] = ["jobs", "results", "files", "bin"];

/// Whether this path on the data volume is a key an Owner typed in for
/// jobs (`door::KEYS`), which a box that is brought back has again.
fn typed_key(path: &str) -> bool {
    let name = path.strip_prefix("vault/key-");
    name.is_some_and(|name| door::KEYS.iter().any(|key| key.0 == name))
}

/// One at a time.
static ONE: Mutex<()> = Mutex::new(());

/// Where what is backed up is.
#[derive(Debug, Clone, Copy)]
pub struct Places<'a> {
    /// The saved state.
    pub state: &'a Path,
    /// The parts of it that are backed up, by their files' names. What
    /// else is there is this machine's own, such as the newest version list
    /// it has accepted, and a backup must not put an older one in its place.
    pub parts: &'a [&'a str],
    /// The data volume.
    pub data: &'a Path,
}

/// What a backup says about itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Head {
    /// The box it is of.
    pub name: String,
    /// When it was made.
    pub at: u64,
    salt: String,
    which: String,
    pieces: u64,
}

fn failed(what: &str) -> impl Fn(io::Error) -> String + '_ {
    move |e| format!("{what}: {e}")
}

// ---- the key

fn key_file(data: &Path) -> PathBuf {
    data.join("vault").join("backup-key")
}

/// Works the key out from a recovery code and keeps it. With no salt, for
/// a code that was just made; with one, for a backup that was brought back.
pub fn keep_key(data: &Path, code: &str, salt: Option<[u8; 16]>) -> Result<(), String> {
    let salt = match salt {
        Some(salt) => salt,
        None => sealed::random().map_err(|e| e.to_string())?,
    };
    let key = Key::from_words(code, &salt);
    let (file, making) = (key_file(data), key_file(data).with_extension("new"));
    let write = || {
        let _ = fs::remove_file(&making);
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&making)?;
        writeln!(to, "{} {}", hex(&salt), hex(key.bytes()))?;
        to.sync_all()?;
        fs::rename(&making, &file)
    };
    write().map_err(failed("the key for backups could not be kept"))
}

fn key(data: &Path) -> Option<([u8; 16], Key)> {
    let kept = fs::read_to_string(key_file(data)).ok()?;
    let (salt, key) = kept.trim().split_once(' ')?;
    Some((unhex(salt)?.try_into().ok()?, Key::kept(unhex(key)?.try_into().ok()?)))
}

/// Whether this box can make a backup: it cannot until a recovery code was
/// made on a version that keeps the key.
pub fn has_key(data: &Path) -> bool {
    key(data).is_some()
}

// ---- how the last one went

/// How the last backup went.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Last {
    /// When.
    pub at: u64,
    /// Why it failed, if it did.
    pub problem: Option<String>,
    /// When the last one that worked was made, if one ever was.
    #[serde(default)]
    pub good: Option<u64>,
}

/// Writes down how a backup went just now, for the pages and for when the
/// next is due.
pub fn note(data: &Path, at: u64, done: &Result<(), String>) {
    let last = Last {
        at,
        problem: done.clone().err(),
        good: match done {
            Ok(()) => Some(at),
            Err(_) => last(data).and_then(|before| before.good),
        },
    };
    let text = serde_json::to_string(&last).unwrap_or_default();
    if let Err(e) = fs::write(data.join("backup-last"), text) {
        eprintln!("pipeosd: how the backup went could not be written down: {e}");
    }
}

/// How the last backup went, if there was one.
pub fn last(data: &Path) -> Option<Last> {
    serde_json::from_str(&fs::read_to_string(data.join("backup-last")).ok()?).ok()
}

// ---- when the next is due

/// The time of day an Owner chose, as a job's schedule has it, on all days.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Chosen {
    /// Each day at this time.
    pub when: When,
    /// When that was chosen: a time that was before it is not caught up with.
    since: u64,
}

/// The time an Owner chose, if one did.
pub fn chosen(state: &State) -> Option<Chosen> {
    let read = state
        .read(&state::BACKUP_TIME)
        .map_err(|e| e.to_string())
        .and_then(|content| {
            content
                .map(serde_json::from_value)
                .transpose()
                .map_err(|e| e.to_string())
        });
    read.unwrap_or_else(|why| {
        eprintln!("pipeosd: the time of the backup cannot be read: {why}");
        None
    })
}

/// Has the box back itself up each day at this time.
pub fn choose(state: &State, hour: u8, minute: u8, zone: &str, now: u64) -> Result<(), String> {
    let when = When {
        days: (0..7).collect(),
        hour,
        minute,
        zone: zone.into(),
    };
    when::check(&when, Path::new(when::ZONES))?;
    let content = serde_json::to_value(Chosen { when, since: now }).map_err(|e| e.to_string())?;
    state.write(&state::BACKUP_TIME, content).map_err(|e| e.to_string())
}

/// Whether the box is to back itself up now. One that failed is tried again
/// after a twenty-fourth of `every`, which is an hour. One that worked is
/// followed by the next `every` later, which is a day; or, with a time
/// chosen, at the next such time, and if the box was off then, once when it
/// is on again.
pub fn is_due(last: &Last, chosen: Option<&Chosen>, every: Duration, now: u64) -> bool {
    let after = |wait: Duration| now >= last.at.saturating_add(wait.as_secs());
    if last.problem.is_some() {
        return after(every / 24);
    }
    let at_time = chosen.and_then(|chosen| {
        let zone = when::Zone::named(&chosen.when.zone, Path::new(when::ZONES)).ok()?;
        let should = when::around(&chosen.when, &zone, now).0;
        Some(should.is_some_and(|should| should >= chosen.since && should > last.at))
    });
    at_time.unwrap_or_else(|| after(every))
}

// ---- the drive

/// Where the two halves begin, and how long each is.
fn halves(size: u64) -> Result<([u64; 2], u64), String> {
    let half = size.saturating_sub(2 * MB) / 2 / MB * MB;
    if half < 16 * MB {
        return Err("the drive is too small for a backup".into());
    }
    Ok(([MB, MB + half], half))
}

/// Whether the drive holds a backup of this box: one that its key marked.
/// That is how the box knows its drive again, day after day.
pub fn is_of_this_box(drive: &mut File, data: &Path) -> bool {
    let Some((_, key)) = key(data) else {
        return false;
    };
    let Ok((starts, _)) = drive.seek(SeekFrom::End(0)).map_err(|e| e.to_string()).and_then(halves) else {
        return false;
    };
    starts
        .into_iter()
        .any(|at| head_at(drive, at).is_some_and(|(head, mark)| same_bytes(&marked(&key, &head), &mark)))
}

/// The head at `at`, if one is there. Whether it is a true one, only its
/// mark under the key says.
fn head_at(drive: &mut File, at: u64) -> Option<(Head, Vec<u8>)> {
    let mut block = vec![0; HEAD as usize];
    drive.seek(SeekFrom::Start(at)).ok()?;
    drive.read_exact(&mut block).ok()?;
    let text = String::from_utf8(block.split(|byte| *byte == 0).next()?.to_vec()).ok()?;
    let mut lines = text.lines();
    let (first, head, mark) = (lines.next()?, lines.next()?, lines.next()?);
    (first == FIRST_LINE).then_some(())?;
    Some((serde_json::from_str(head).ok()?, unhex(mark)?))
}

fn marked(key: &Key, head: &Head) -> [u8; 32] {
    key.mark(serde_json::to_string(head).unwrap_or_default().as_bytes())
}

/// Takes what is written, and seals it a piece at a time.
struct Sealing<'a> {
    drive: &'a mut File,
    pieces: Pieces,
    held: Vec<u8>,
    /// How much room is left in the half.
    room: u64,
    written: u64,
}

impl Sealing<'_> {
    fn piece(&mut self, last: bool) -> io::Result<()> {
        let rest = self.held.split_off(self.held.len().min(PIECE));
        let mut piece = std::mem::replace(&mut self.held, rest);
        self.pieces.seal(&mut piece, last).map_err(io::Error::other)?;
        let length = u32::try_from(piece.len()).map_err(io::Error::other)?;
        let takes = 4 + u64::from(length);
        if takes > self.room {
            return Err(io::Error::other(
                "there is more on this box than the drive has room for",
            ));
        }
        self.room -= takes;
        self.written += 1;
        self.drive.write_all(&length.to_be_bytes())?;
        self.drive.write_all(&piece)
    }
}

impl Write for Sealing<'_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.held.extend_from_slice(bytes);
        while self.held.len() > PIECE {
            self.piece(false)?;
        }
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Gives what was sealed, a piece at a time, and fails at the first piece
/// that is not what was sealed there.
struct Opening<'a> {
    drive: &'a mut File,
    pieces: Pieces,
    held: Vec<u8>,
    given: usize,
    left: u64,
}

impl Read for Opening<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        while self.given == self.held.len() {
            if self.left == 0 {
                return Ok(0);
            }
            let mut length = [0; 4];
            self.drive.read_exact(&mut length)?;
            let length = u32::from_be_bytes(length) as usize;
            if length > PIECE + LONGER {
                return Err(io::Error::other("the backup is damaged"));
            }
            self.held.resize(length, 0);
            self.drive.read_exact(&mut self.held)?;
            self.left -= 1;
            self.pieces
                .open(&mut self.held, self.left == 0)
                .map_err(|_| io::Error::other("the backup is damaged, or is not whole"))?;
            self.given = 0;
        }
        let some = (self.held.len() - self.given).min(into.len());
        into[..some].copy_from_slice(&self.held[self.given..self.given + some]);
        self.given += some;
        Ok(some)
    }
}

// ---- what is in it

/// A folder or a file: `D` or `F`, which place, its mode, owner and group,
/// its path there, and for a file how long it is and then all of it. `E`
/// ends the list.
fn record(to: &mut impl Write, kind: u8, place: u8, about: &fs::Metadata, path: &str) -> io::Result<()> {
    let length = u16::try_from(path.len()).map_err(io::Error::other)?;
    to.write_all(&[kind, place])?;
    for number in [about.mode() & 0o7777, about.uid(), about.gid()] {
        to.write_all(&number.to_be_bytes())?;
    }
    to.write_all(&length.to_be_bytes())?;
    to.write_all(path.as_bytes())
}

/// Writes a folder and all that is in it. What is neither a folder nor a
/// file is left out, and so is what is being made at this moment.
fn put(to: &mut impl Write, place: u8, root: &Path, path: &str) -> io::Result<()> {
    let here = root.join(path);
    let about = fs::symlink_metadata(&here)?;
    if about.is_dir() {
        record(to, b'D', place, &about, path)?;
        let mut names: Vec<String> = fs::read_dir(&here)?
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with(".making") && !name.starts_with(".new-"))
            .collect();
        names.sort();
        for name in names {
            put(to, place, root, &format!("{path}/{name}"))?;
        }
    } else if about.is_file() {
        record(to, b'F', place, &about, path)?;
        to.write_all(&about.len().to_be_bytes())?;
        // as long as it was a moment ago, whatever is done to it meanwhile
        let copied = io::copy(&mut File::open(&here)?.take(about.len()), to)?;
        io::copy(&mut io::repeat(0).take(about.len() - copied), to)?;
    }
    Ok(())
}

fn all(to: &mut impl Write, places: Places<'_>) -> io::Result<()> {
    for part in places.parts {
        if places.state.join(part).is_file() {
            put(to, 0, places.state, part)?;
        }
    }
    for folder in OF_DATA {
        if places.data.join(folder).exists() {
            put(to, 1, places.data, folder)?;
        }
    }
    for key in door::KEYS {
        let path = format!("vault/key-{}", key.0);
        if places.data.join(&path).is_file() {
            put(to, 1, places.data, &path)?;
        }
    }
    to.write_all(b"E")
}

fn number<const N: usize>(from: &mut impl Read) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    from.read_exact(&mut bytes)?;
    Ok(bytes)
}

/// Reads what [`all`] wrote. With no places it is only read, which shows
/// that every piece is there and true before anything on the box changes.
fn take(from: &mut impl Read, places: Option<Places<'_>>) -> io::Result<()> {
    loop {
        let [kind] = number(from)?;
        if kind == b'E' {
            return Ok(());
        }
        let [place] = number(from)?;
        let [mode, owner, group] = [(); 3].map(|()| number(from).map(u32::from_be_bytes));
        let (mode, owner, group) = (mode?, owner?, group?);
        let mut path = vec![0; usize::from(u16::from_be_bytes(number(from)?))];
        from.read_exact(&mut path)?;
        let path = String::from_utf8(path).map_err(io::Error::other)?;
        let length = if kind == b'F' {
            u64::from_be_bytes(number(from)?)
        } else {
            0
        };
        // nothing but names, and of the data volume only what is backed up
        let plain = Path::new(&path)
            .components()
            .all(|part| matches!(part, Component::Normal(_)));
        let first = path.split('/').next().unwrap_or_default();
        let known = match place {
            0 => kind == b'F' && !path.contains('/'),
            1 => OF_DATA.contains(&first) || (kind == b'F' && typed_key(&path)),
            _ => false,
        };
        if !plain || !known || !matches!(kind, b'D' | b'F') {
            return Err(io::Error::other("the backup holds something that is not a backup's"));
        }
        // of the saved state, only the parts that were asked for
        let Some(places) = places.filter(|places| place != 0 || places.parts.contains(&path.as_str())) else {
            io::copy(&mut from.take(length), &mut io::sink())?;
            continue;
        };
        let to = if place == 0 { places.state } else { places.data }.join(&path);
        if kind == b'D' {
            fs::create_dir_all(&to)?;
        } else {
            let mut file = OpenOptions::new().write(true).create(true).truncate(true).open(&to)?;
            if io::copy(&mut from.take(length), &mut file)? != length {
                return Err(io::Error::other("the backup ends in the middle of a file"));
            }
            file.sync_all()?;
        }
        chown(&to, Some(owner), Some(group))?;
        fs::set_permissions(&to, fs::Permissions::from_mode(mode))?;
    }
}

// ---- the two things it does

/// Makes a backup on the drive, over the older of the two it holds.
pub fn make(drive: &mut File, places: Places<'_>, name: &str, now: u64) -> Result<Head, String> {
    let Ok(_one) = ONE.try_lock() else {
        return Err("a backup is being made already".into());
    };
    let Some((salt, key)) = key(places.data) else {
        return Err("this box has no key for backups yet: make a new recovery code, and it will".into());
    };
    let size = drive
        .seek(SeekFrom::End(0))
        .map_err(failed("the drive cannot be read"))?;
    let (starts, half) = halves(size)?;
    let ours = |found: Option<(Head, Vec<u8>)>| found.filter(|(head, mark)| same_bytes(&marked(&key, head), mark));
    let ages = starts.map(|at| ours(head_at(drive, at)).map_or(0, |(head, _)| head.at));
    let start = if ages[0] <= ages[1] { starts[0] } else { starts[1] };
    let which = sealed::random().map_err(|e| e.to_string())?;
    let mut write = || {
        // no head until all of it is there
        drive.seek(SeekFrom::Start(start))?;
        drive.write_all(&vec![0; HEAD as usize])?;
        drive.sync_all()?;
        let mut sealing = Sealing {
            pieces: Pieces::of(&key, &which).map_err(io::Error::other)?,
            drive: &mut *drive,
            held: Vec::new(),
            room: half - HEAD,
            written: 0,
        };
        all(&mut sealing, places)?;
        sealing.piece(true)?;
        let head = Head {
            name: name.into(),
            at: now,
            salt: hex(&salt),
            which: hex(&which),
            pieces: sealing.written,
        };
        drive.sync_all()?;
        let text = serde_json::to_string(&head).map_err(io::Error::other)?;
        drive.seek(SeekFrom::Start(start))?;
        drive.write_all(format!("{FIRST_LINE}\n{text}\n{}\n", hex(&marked(&key, &head))).as_bytes())?;
        drive.sync_all()?;
        Ok(head)
    };
    write().map_err(|e: io::Error| format!("the backup was not made: {e}"))
}

/// The newest backup on the drive that this recovery code opens.
fn newest(drive: &mut File, code: &str) -> Result<(u64, Head, Key), String> {
    let size = drive
        .seek(SeekFrom::End(0))
        .map_err(failed("the drive cannot be read"))?;
    let (starts, _) = halves(size)?;
    let mut found: Vec<(u64, Head, Key)> = Vec::new();
    let mut any = false;
    for start in starts {
        let Some((head, mark)) = head_at(drive, start) else {
            continue;
        };
        any = true;
        let Some(salt) = unhex(&head.salt).and_then(|salt| <[u8; 16]>::try_from(salt).ok()) else {
            continue;
        };
        let key = Key::from_words(code, &salt);
        if same_bytes(&marked(&key, &head), &mark) {
            found.push((start, head, key));
        }
    }
    found.sort_by_key(|(_, head, _)| head.at);
    found.pop().ok_or_else(|| {
        if any {
            "that is not the recovery code this backup was made with".into()
        } else {
            "there is no backup on this drive".into()
        }
    })
}

/// The parts of the saved state, by name, as a backup has them.
pub type Parts = BTreeMap<String, Vec<u8>>;

/// Reads the saved state at the start of a backup, which [`all`] wrote
/// before anything of the data volume.
fn state_parts(from: &mut impl Read) -> io::Result<Parts> {
    let mut parts = Parts::new();
    loop {
        let [kind] = number(from)?;
        if kind != b'F' {
            return Ok(parts);
        }
        let [place] = number(from)?;
        if place != 0 {
            return Ok(parts);
        }
        let _mode_owner_group: [u8; 12] = number(from)?;
        let mut path = vec![0; usize::from(u16::from_be_bytes(number(from)?))];
        from.read_exact(&mut path)?;
        let length = u64::from_be_bytes(number(from)?);
        let mut content = Vec::new();
        if length > MB || from.take(length).read_to_end(&mut content)? as u64 != length {
            return Err(io::Error::other("the backup is damaged"));
        }
        parts.insert(String::from_utf8(path).map_err(io::Error::other)?, content);
    }
}

/// What the newest backup on the drive that the code opens says of the box
/// it is of. Nothing is changed.
pub fn look(drive: &mut File, code: &str) -> Result<(Head, Parts), String> {
    let (start, head, key) = newest(drive, code)?;
    let which: [u8; 16] = unhex(&head.which)
        .and_then(|which| which.try_into().ok())
        .ok_or("the backup is damaged")?;
    let mut read = || {
        drive.seek(SeekFrom::Start(start + HEAD))?;
        state_parts(&mut Opening {
            pieces: Pieces::of(&key, &which).map_err(io::Error::other)?,
            drive: &mut *drive,
            held: Vec::new(),
            given: 0,
            left: head.pieces,
        })
    };
    let parts = read().map_err(failed("the backup cannot be read"))?;
    Ok((head, parts))
}

/// Brings back the newest backup on the drive that the code opens: all of
/// it is read once before anything on the box is changed.
pub fn bring_back(drive: &mut File, places: Places<'_>, code: &str) -> Result<Head, String> {
    let Ok(_one) = ONE.try_lock() else {
        return Err("a backup is being brought back already".into());
    };
    let (start, head, key) = newest(drive, code)?;
    let which: [u8; 16] = unhex(&head.which)
        .and_then(|which| which.try_into().ok())
        .ok_or("the backup is damaged")?;
    let mut pass = |places: Option<Places<'_>>| {
        drive.seek(SeekFrom::Start(start + HEAD))?;
        let mut opening = Opening {
            pieces: Pieces::of(&key, &which).map_err(io::Error::other)?,
            drive: &mut *drive,
            held: Vec::new(),
            given: 0,
            left: head.pieces,
        };
        take(&mut opening, places)
    };
    pass(None).map_err(failed("nothing was changed"))?;
    for folder in OF_DATA {
        let old = places.data.join(folder);
        if old.exists() {
            fs::remove_dir_all(&old).map_err(failed("what was on this box could not be cleared"))?;
        }
    }
    pass(Some(places)).map_err(failed("the backup was not all brought back"))?;
    let salt = unhex(&head.salt).and_then(|salt| salt.try_into().ok());
    keep_key(places.data, code, salt)?;
    Ok(head)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A box with a little on it, and a drive of 40 MB.
    fn a_box(name: &str) -> (PathBuf, File) {
        let dir = std::env::temp_dir().join(format!("pipeos-backup-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        for folder in ["state", "vault", "files", "jobs/hours/files"] {
            fs::create_dir_all(dir.join(folder)).unwrap();
        }
        let drive = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(true)
            .open(dir.join("drive"))
            .unwrap();
        drive.set_len(40 * MB).unwrap();
        (dir, drive)
    }

    fn places(dir: &Path) -> (PathBuf, PathBuf) {
        (dir.join("state"), dir.to_path_buf())
    }

    #[test]
    fn a_chosen_time_gives_one_backup_a_day_when_the_clocks_change() {
        let day = Duration::from_secs(86_400);
        // 01:30 in London is skipped on 2027-03-28 and comes twice on 2027-10-31
        let chosen = Chosen {
            when: When {
                days: (0..7).collect(),
                hour: 1,
                minute: 30,
                zone: "Europe/London".into(),
            },
            since: 0,
        };
        // from noon two days before each, for four days, looking every minute
        for from in [1_806_062_400, 1_824_811_200] {
            let mut last = Last {
                at: from,
                problem: None,
                good: Some(from),
            };
            let mut made = 0;
            for now in (from..from + 4 * 86_400).step_by(60) {
                if is_due(&last, Some(&chosen), day, now) {
                    (last.at, made) = (now, made + 1);
                }
            }
            assert_eq!(made, 4, "{from}");
        }
    }

    #[test]
    fn a_box_comes_back_as_it_was_and_only_with_its_code() {
        let (old, mut drive) = a_box("old");
        let (state, data) = places(&old);
        let here = Places {
            state: &state,
            parts: &["name"],
            data: &data,
        };
        fs::write(state.join("name"), "front-desk").unwrap();
        fs::write(state.join("this-machines-own"), "old").unwrap();
        // more than one piece
        let large: Vec<u8> = (0..3_000_000u32).map(|i| (i % 251) as u8).collect();
        fs::write(old.join("files/May hours.csv"), &large).unwrap();
        fs::write(old.join("jobs/hours/run"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(old.join("jobs/hours/run"), fs::Permissions::from_mode(0o750)).unwrap();
        // a key an Owner typed in is in it, and nothing else of the vault
        fs::write(old.join("vault/key-GH_TOKEN"), "token").unwrap();
        fs::set_permissions(old.join("vault/key-GH_TOKEN"), fs::Permissions::from_mode(0o600)).unwrap();
        fs::write(old.join("vault/key"), "the vault's own").unwrap();
        assert!(!is_of_this_box(&mut drive, &data));
        assert!(
            make(&mut drive, here, "front-desk", 100)
                .unwrap_err()
                .contains("no key")
        );
        keep_key(&data, "otter-12 plum-07", None).unwrap();
        make(&mut drive, here, "front-desk", 100).unwrap();
        assert!(is_of_this_box(&mut drive, &data));
        // a second, with a change, lands in the other half
        fs::write(state.join("name"), "reception").unwrap();
        make(&mut drive, here, "reception", 200).unwrap();

        let (new, _) = a_box("new");
        let (state, data) = places(&new);
        let there = Places {
            state: &state,
            parts: &["name"],
            data: &data,
        };
        fs::write(new.join("files/left-over"), "x").unwrap();
        let refused = bring_back(&mut drive, there, "otter-12 plum-08").unwrap_err();
        assert!(refused.contains("not the recovery code"), "{refused}");
        assert!(new.join("files/left-over").exists());
        let head = bring_back(&mut drive, there, "otter-12 plum-07").unwrap();
        assert_eq!((head.name.as_str(), head.at), ("reception", 200));
        assert_eq!(fs::read_to_string(state.join("name")).unwrap(), "reception");
        assert!(!state.join("this-machines-own").exists());
        assert_eq!(fs::read(new.join("files/May hours.csv")).unwrap(), large);
        assert!(!new.join("files/left-over").exists());
        let run = fs::metadata(new.join("jobs/hours/run")).unwrap();
        assert_eq!(run.mode() & 0o7777, 0o750);
        assert_eq!(fs::read_to_string(new.join("vault/key-GH_TOKEN")).unwrap(), "token");
        assert_eq!(
            fs::metadata(new.join("vault/key-GH_TOKEN")).unwrap().mode() & 0o7777,
            0o600
        );
        assert!(!new.join("vault/key").exists());
        // and it can make its own backups from then on
        assert!(has_key(&data));

        // a look gives the saved state; a part not asked for is not brought
        let (head, parts) = look(&mut drive, "otter-12 plum-07").unwrap();
        assert_eq!((head.at, parts["name"].as_slice()), (200, b"reception".as_slice()));
        fs::write(state.join("name"), "its own").unwrap();
        bring_back(&mut drive, Places { parts: &[], ..there }, "otter-12 plum-07").unwrap();
        assert_eq!(fs::read_to_string(state.join("name")).unwrap(), "its own");

        // a piece that was changed on the drive: nothing on the box changes
        let (start, _, _) = newest(&mut drive, "otter-12 plum-07").unwrap();
        drive.seek(SeekFrom::Start(start + HEAD + 100)).unwrap();
        drive.write_all(b"changed").unwrap();
        fs::write(new.join("files/kept"), "x").unwrap();
        assert!(
            bring_back(&mut drive, there, "otter-12 plum-07")
                .unwrap_err()
                .contains("nothing was changed")
        );
        assert!(new.join("files/kept").exists());
        for dir in [old, new] {
            fs::remove_dir_all(dir).unwrap();
        }
    }
}
