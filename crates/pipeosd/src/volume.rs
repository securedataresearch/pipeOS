//! The box's data volume, encrypted (#439): partition 4 is a LUKS2 volume,
//! AES-256 in XTS mode, whose key exists nowhere but in the kernel while
//! the box runs.
//!
//! Two things open it. A secret of 256 bits that this machine's security
//! chip works out (`chip.rs`), so that the box starts with nobody there; what
//! the chip is asked is kept in the volume's header, and the secret nowhere.
//! And the recovery code, for when the
//! stick is in another machine. Each is as hard to guess as the key itself,
//! so neither goes through a slow derivation.
//!
//! **What is never done is to format a volume that holds something.** One is
//! made only where the partition holds an empty file system, as every new
//! stick's does, or where the partition's name says that making it was cut
//! short. That name is put back before anything is kept there. A volume
//! that cannot be read, for whatever reason, is left as it is.

use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use door::VolumeState;
use serde::{Deserialize, Serialize};

use crate::chip::{Chip, Question, run};

/// What the open volume is called, under `/dev/mapper`.
const OPEN: &str = "pipeos-data";

/// The partition's name while the volume is being made, and after.
const MAKING: &str = "PIPEOS-MAKING";
const MADE: &str = "PIPEOS-DATA";

/// The places for keys: two for the chip's and two for the recovery code's,
/// so that a new one is there before the old one goes. What the chip is asked
/// is kept in the token of the same number.
const CHIPS: [u8; 2] = [0, 1];
const CODES: [u8; 2] = [2, 3];

/// The kind of our tokens.
const TOKEN: &str = "pipeos-chip";

/// A key of 256 random bits gains nothing from being derived slowly, and a
/// box would wait for it at every start.
const FAST: [&str; 6] = [
    "--hash",
    "sha512",
    "--pbkdf",
    "pbkdf2",
    "--pbkdf-force-iterations",
    "1000",
];

/// What `pipeos-data` found at this start, for `pipeosd` to read.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Found {
    state: VolumeState,
    device: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Token {
    #[serde(rename = "type")]
    kind: String,
    keyslots: Vec<String>,
    question: Question,
}

/// The volume of the box that runs, as it was found at its start.
#[derive(Debug, Clone)]
pub struct Volume {
    device: PathBuf,
    chip: Chip,
}

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

fn note(run_dir: &Path) -> PathBuf {
    run_dir.join("volume")
}

fn found(run_dir: &Path) -> Option<Found> {
    serde_json::from_slice(&fs::read(note(run_dir)).ok()?).ok()
}

/// What became of the volume at this start; `None` where nobody looked, as
/// in the installer.
pub fn state(run_dir: &Path) -> Option<VolumeState> {
    found(run_dir).map(|found| found.state)
}

/// Opens the data volume at `device`, partition 4 of `disk`, and makes it
/// first if the stick is new. Returns what to mount; `None` when nothing on
/// the stick can be or may be used, and the box starts to say so.
pub fn meet(device: &Path, disk: &Path, chip: &Chip, run_dir: &Path) -> Result<Option<PathBuf>, String> {
    let volume = Volume {
        device: device.to_path_buf(),
        chip: chip.clone(),
    };
    let (state, mount) = volume.meet(disk, run_dir)?;
    let text = serde_json::to_vec(&Found {
        state,
        device: volume.device,
    })
    .map_err(|e| e.to_string())?;
    fs::write(note(run_dir), text).map_err(|e| e.to_string())?;
    Ok(mount)
}

fn luks(args: &[&OsStr], given: &[u8]) -> Result<Vec<u8>, String> {
    run("cryptsetup", args, given, None)
}

fn words<'a>(words: &[&'a str]) -> Vec<&'a OsStr> {
    words.iter().map(|word| OsStr::new(*word)).collect()
}

impl Volume {
    /// The encrypted volume this box runs on; `None` when it is not.
    pub fn running(chip: Chip, run_dir: &Path) -> Option<Self> {
        let found = found(run_dir)?;
        (found.state == VolumeState::Encrypted).then_some(Self {
            device: found.device,
            chip,
        })
    }

    /// The volume that did not open here.
    pub fn locked(chip: Chip, run_dir: &Path) -> Option<Self> {
        let found = found(run_dir)?;
        (found.state == VolumeState::Locked).then_some(Self {
            device: found.device,
            chip,
        })
    }

    fn meet(&self, disk: &Path, run_dir: &Path) -> Result<(VolumeState, Option<PathBuf>), String> {
        let plain = Ok((VolumeState::Plain, Some(self.device.clone())));
        let cut_short = part_name(disk)? == MAKING;
        if !cut_short {
            if luks(&[OsStr::new("isLuks"), self.device.as_os_str()], b"").is_ok() {
                return Ok(match self.open_by_chip() {
                    Ok(at) => (VolumeState::Encrypted, Some(at)),
                    Err(why) => {
                        eprintln!("pipeosd: the data volume is locked: {why}");
                        (VolumeState::Locked, None)
                    }
                });
            }
            if !is_empty(&self.device, run_dir)? {
                return plain;
            }
        }
        let question = Question::new()?;
        // asked twice before anything is written: a chip that does not
        // answer the same again is no better than none
        let secret = self.chip.answer(&question).and_then(|secret| {
            let same = crypto::same_bytes(&self.chip.answer(&question)?, &secret);
            same.then_some(secret)
                .ok_or_else(|| "it does not answer the same twice".to_string())
        });
        match secret {
            Ok(secret) => Ok((VolumeState::Encrypted, Some(self.make(disk, &secret, question)?))),
            Err(why) => {
                eprintln!("pipeosd: the data volume is not made, for want of the security chip: {why}");
                Ok((VolumeState::NoChip, None))
            }
        }
    }

    /// Makes the volume, with nothing in it. Cut short anywhere, it is made
    /// again from the beginning at the next start.
    fn make(&self, disk: &Path, secret: &[u8], question: Question) -> Result<PathBuf, String> {
        eprintln!("pipeosd: making the encrypted data volume");
        name_part(disk, MAKING)?;
        let mut args = words(&["luksFormat", "--batch-mode", "--type", "luks2"]);
        args.extend(words(&["--cipher", "aes-xts-plain64", "--key-size", "512"]));
        args.extend(words(&FAST));
        args.extend(words(&["--key-slot", "0", "--key-file", "-"]));
        args.push(self.device.as_os_str());
        luks(&args, secret)?;
        self.keep_token(CHIPS[0], question)?;
        let at = self.open_with(secret)?;
        let mut args = words(&["-q", "-F", "-t", "ext4", "-L", MADE, "-E", "root_owner=0:0"]);
        args.push(at.as_os_str());
        run("mke2fs", &args, b"", None)?;
        run(
            "blockdev",
            &[OsStr::new("--flushbufs"), self.device.as_os_str()],
            b"",
            None,
        )?;
        run("sync", &[], b"", None)?;
        name_part(disk, MADE)?;
        // or whatever is kept there from now on would be formatted next time
        if part_name(disk)? != MADE {
            return Err("the box's disk did not take the name of its data partition".into());
        }
        eprintln!("pipeosd: the data volume is new, and encrypted");
        Ok(at)
    }

    fn open_with(&self, key: &[u8]) -> Result<PathBuf, String> {
        let mut args = words(&["open", "--type", "luks2", "--key-file", "-"]);
        args.extend([self.device.as_os_str(), OsStr::new(OPEN)]);
        luks(&args, key)?;
        Ok(Path::new("/dev/mapper").join(OPEN))
    }

    /// The chip's secrets for this volume: one, or two if the box was cut
    /// short while it was taken over. Any chip gives an answer, so whether
    /// it is the right one shows only when it opens the volume.
    fn secrets(&self) -> impl Iterator<Item = Result<Vec<u8>, String>> {
        CHIPS
            .into_iter()
            .filter_map(|place| self.token(place).ok())
            .map(|token| self.chip.answer(&token.question))
    }

    /// The secret that opens the volume.
    fn secret(&self) -> Result<Vec<u8>, String> {
        let mut why = "it is not for a security chip to open".to_string();
        for secret in self.secrets() {
            match secret.and_then(|secret| self.opens(&secret).map(|()| secret)) {
                Ok(secret) => return Ok(secret),
                Err(no) => why = no,
            }
        }
        Err(why)
    }

    /// Whether a key opens the volume; it is not opened.
    fn opens(&self, key: &[u8]) -> Result<(), String> {
        let mut args = words(&["open", "--test-passphrase", "--type", "luks2", "--key-file", "-"]);
        args.push(self.device.as_os_str());
        luks(&args, key).map(|_| ())
    }

    fn open_by_chip(&self) -> Result<PathBuf, String> {
        self.open_with(&self.secret()?)
    }

    fn token(&self, place: u8) -> Result<Token, String> {
        let place = place.to_string();
        let mut args = words(&["token", "export", "--token-id", &place]);
        args.push(self.device.as_os_str());
        let token: Token = serde_json::from_slice(&luks(&args, b"")?).map_err(|e| e.to_string())?;
        (token.kind == TOKEN)
            .then_some(token)
            .ok_or_else(|| "not a token of ours".into())
    }

    fn keep_token(&self, place: u8, question: Question) -> Result<(), String> {
        let place = place.to_string();
        let token = Token {
            kind: TOKEN.into(),
            keyslots: vec![place.clone()],
            question,
        };
        let text = serde_json::to_vec(&token).map_err(|e| e.to_string())?;
        let mut args = words(&["token", "import", "--token-id", &place, "--json-file", "-"]);
        args.push(self.device.as_os_str());
        luks(&args, &text).map(|_| ())
    }

    /// The places that hold a key.
    fn taken(&self) -> Result<Vec<u8>, String> {
        #[derive(Deserialize)]
        struct Header {
            keyslots: std::collections::BTreeMap<u8, serde_json::Value>,
        }
        let mut args = words(&["luksDump", "--dump-json-metadata"]);
        args.push(self.device.as_os_str());
        let header: Header = serde_json::from_slice(&luks(&args, b"")?).map_err(|e| e.to_string())?;
        Ok(header.keyslots.into_keys().collect())
    }

    /// Puts another key in the free one of two places, with a key that
    /// opens the volume already, and says which.
    fn add(&self, places: [u8; 2], opens: &[u8], new: &[u8]) -> Result<u8, String> {
        let taken = self.taken()?;
        let free = places.into_iter().find(|place| !taken.contains(place));
        let place = match free {
            Some(place) => place,
            // a change that was cut short left both: the newer one was
            // never told to anybody
            None => {
                self.drop_key(places[1])?;
                places[1]
            }
        };
        let desk = self.chip.desk()?;
        let file = |name: &str, bytes: &[u8]| {
            let path = desk.file(name);
            let mut options = fs::OpenOptions::new();
            options.write(true).create_new(true).mode(0o600);
            options
                .open(&path)
                .and_then(|mut file| file.write_all(bytes))
                .map(|()| path)
                .map_err(|e| e.to_string())
        };
        let (opens, new) = (file("opens", opens)?, file("new", new)?);
        let number = place.to_string();
        let mut args = words(&["luksAddKey", "--batch-mode", "--key-slot", &number]);
        args.extend(words(&FAST));
        args.extend([OsStr::new("--key-file"), opens.as_os_str()]);
        args.extend([self.device.as_os_str(), new.as_os_str()]);
        luks(&args, b"")?;
        Ok(place)
    }

    fn drop_key(&self, place: u8) -> Result<(), String> {
        let place = place.to_string();
        // the token goes first: one without its key says nothing true
        let mut args = words(&["token", "remove", "--token-id", &place]);
        args.push(self.device.as_os_str());
        let _ = luks(&args, b"");
        let mut args = words(&["luksKillSlot", "--batch-mode"]);
        args.extend([self.device.as_os_str(), OsStr::new(&place)]);
        luks(&args, b"").map(|_| ())
    }

    /// Has only the key at `kept` open the volume, of the two places it is
    /// one of.
    fn drop_others(&self, places: [u8; 2], kept: u8) -> Result<(), String> {
        let taken = self.taken()?;
        places
            .into_iter()
            .filter(|place| *place != kept && taken.contains(place))
            .try_for_each(|place| self.drop_key(place))
    }

    /// Whether a recovery code opens it.
    pub fn has_code(&self) -> bool {
        self.taken()
            .is_ok_and(|taken| CODES.iter().any(|place| taken.contains(place)))
    }

    /// Lets a new recovery code open the volume, does `keep`, which has the
    /// box take it as its code, and then ends the old one. If `keep` fails
    /// the old one is still the code and the new one opens nothing.
    pub fn change_code<T>(&self, code: &str, keep: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        let place = self.add(CODES, &self.secret()?, code.as_bytes())?;
        match keep() {
            Ok(done) => {
                self.drop_others(CODES, place)?;
                Ok(done)
            }
            Err(why) => {
                self.drop_key(place)?;
                Err(why)
            }
        }
    }

    /// Takes the volume over for this machine's chip, by the recovery code:
    /// from the next start it opens by itself here, and no longer where it
    /// came from.
    pub fn take_over(&self, code: &str) -> Result<(), String> {
        let _one = ONE_AT_A_TIME.lock().unwrap_or_else(PoisonError::into_inner);
        self.opens(code.as_bytes())
            .map_err(|_| "that is not the recovery code of the box this disk is from")?;
        let question = Question::new()?;
        let secret = self
            .chip
            .answer(&question)
            .map_err(|why| format!("this machine's security chip (TPM) does not work: {why}"))?;
        let place = self.add(CHIPS, code.as_bytes(), &secret)?;
        self.keep_token(place, question)?;
        self.drop_others(CHIPS, place)
    }
}

/// Whether a partition holds a file system with nothing in it, as a new
/// stick's does. One that is not a file system we know is not empty.
fn is_empty(device: &Path, run_dir: &Path) -> Result<bool, String> {
    let at = run_dir.join("looking-at");
    fs::create_dir_all(&at).map_err(|e| e.to_string())?;
    let mut args = words(&["-t", "ext4", "-o", "ro,nodev,nosuid,noexec"]);
    args.extend([device.as_os_str(), at.as_os_str()]);
    if run("mount", &args, b"", None).is_err() {
        return Ok(false);
    }
    let inside = fs::read_dir(&at).and_then(|entries| {
        let names: Result<Vec<_>, _> = entries.map(|entry| entry.map(|entry| entry.file_name())).collect();
        names
    });
    run("umount", &[at.as_os_str()], b"", None)?;
    Ok(inside.is_ok_and(|names| names.iter().all(|name| name == "lost+found")))
}

fn part_name(disk: &Path) -> Result<String, String> {
    let name = run(
        "sfdisk",
        &[OsStr::new("--part-label"), disk.as_os_str(), OsStr::new("4")],
        b"",
        None,
    )?;
    Ok(String::from_utf8_lossy(&name).trim().to_string())
}

fn name_part(disk: &Path, name: &str) -> Result<(), String> {
    let mut args = words(&["-q", "--no-reread", "--no-tell-kernel", "--part-label"]);
    args.extend([disk.as_os_str(), OsStr::new("4"), OsStr::new(name)]);
    run("sfdisk", &args, b"", None)?;
    run("sync", &[], b"", None).map(|_| ())
}
