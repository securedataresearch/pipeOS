//! The machine's security chip, a TPM 2.0 (#439): it closes a secret so
//! that only the same chip opens it again, with nobody present.
//!
//! The chip is asked through Alpine's `tpm2-tools`. A secret goes to them
//! and comes from them on their standard input and output, and never on a
//! command line. What they keep between two steps is in a folder in memory
//! that is root's alone, and gone after.
//!
//! What is closed is encrypted by a key that the chip works out anew each
//! time from a seed it never gives away. That is symmetric encryption, with
//! 256 bits where the chip can and 128 where it cannot; which one is
//! written beside it.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crypto::password::{hex, unhex};
use crypto::{same_bytes, sealed};
use serde::{Deserialize, Serialize};

/// The chip's name under `/dev`, as the kernel offers it to several askers
/// at once.
const DEVICE: &str = "tpmrm0";

/// The keys a chip is asked to close with, the best first.
const UNDER: [&str; 2] = ["ecc256:aes256cfb", "ecc256:aes128cfb"];

/// The format of what is closed.
const FORMAT: u32 = 1;

/// A secret the chip closed. Without that chip it is worth nothing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Closed {
    format: u32,
    /// Which of [`UNDER`] it is closed with.
    under: String,
    public: String,
    private: String,
}

/// Runs a program with something on its standard input, and gives what it
/// printed. A tool of the chip's is told which chip, and where to work.
pub(crate) fn run(
    program: &str,
    args: &[&OsStr],
    given: &[u8],
    chip: Option<(&Path, &Path)>,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some((device, folder)) = chip {
        command
            .env("TPM2TOOLS_TCTI", format!("device:{}", device.display()))
            .current_dir(folder);
    }
    let mut running = command
        .spawn()
        .map_err(|e| format!("{program} could not be run: {e}"))?;
    if let Some(mut input) = running.stdin.take() {
        // one that ends without reading it says why itself
        let _ = input.write_all(given);
    }
    let done = running.wait_with_output().map_err(|e| format!("{program}: {e}"))?;
    if done.status.success() {
        return Ok(done.stdout);
    }
    let said = String::from_utf8_lossy(&done.stderr);
    let why = said
        .lines()
        .find(|line| line.starts_with("ERROR: "))
        .or_else(|| said.lines().rfind(|line| !line.trim().is_empty()))
        .unwrap_or("it did not say why");
    Err(format!("{program} failed: {}", why.trim_start_matches("ERROR: ")))
}

/// Where the chip is, and where in memory it may be worked at.
#[derive(Debug, Clone)]
pub struct Chip {
    device: PathBuf,
    run_dir: PathBuf,
}

/// A folder in memory for one use of the chip.
pub(crate) struct Desk {
    device: PathBuf,
    folder: PathBuf,
}

impl Desk {
    fn of(chip: &Chip) -> Result<Self, String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let folder = chip
            .run_dir
            .join(format!("chip-{}", NEXT.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&folder);
        DirBuilder::new()
            .mode(0o700)
            .create(&folder)
            .map_err(|e| format!("{} cannot be made: {e}", folder.display()))?;
        Ok(Self {
            device: chip.device.clone(),
            folder,
        })
    }

    pub(crate) fn file(&self, name: &str) -> PathBuf {
        self.folder.join(name)
    }

    /// Runs one of the chip's tools, and gives what it printed.
    fn run(&self, tool: &str, args: &[&OsStr], given: &[u8]) -> Result<Vec<u8>, String> {
        run(tool, args, given, Some((&self.device, &self.folder)))
    }

    /// Has the chip work out the key that others are closed under.
    fn parent(&self, under: &str) -> Result<PathBuf, String> {
        let parent = self.file("parent");
        let args = ["-Q", "-C", "o", "-g", "sha256", "-G", under, "-c"].map(OsStr::new);
        self.run("tpm2_createprimary", &[&args[..], &[parent.as_os_str()]].concat(), b"")?;
        Ok(parent)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

impl Chip {
    /// The chip among the devices in `dev_root` (normally `/dev`).
    pub fn at(dev_root: &Path, run_dir: &Path) -> Self {
        Self {
            device: dev_root.join(DEVICE),
            run_dir: run_dir.to_path_buf(),
        }
    }

    /// A folder in memory, root's alone, for as long as it is held.
    pub(crate) fn desk(&self) -> Result<Desk, String> {
        Desk::of(self)
    }

    /// Whether the machine has a chip that is switched on.
    pub fn is_there(&self) -> bool {
        self.device.exists()
    }

    /// Has the chip close a secret of at most 128 bytes.
    pub fn close(&self, secret: &[u8]) -> Result<Closed, String> {
        let desk = Desk::of(self)?;
        let mut tried = Err("no kind of key was tried".to_string());
        for under in UNDER {
            tried = desk.parent(under).map(|parent| (under, parent));
            if tried.is_ok() {
                break;
            }
        }
        let (under, parent) = tried?;
        let (public, private) = (desk.file("public"), desk.file("private"));
        // it opens for this chip and no other, and asks for no password, so
        // that nobody has to be there when the box starts
        let attributes = "fixedtpm|fixedparent|userwithauth|noda";
        let mut args = vec![OsStr::new("-Q"), OsStr::new("-C"), parent.as_os_str()];
        args.extend(["-i", "-", "-a", attributes, "-u"].map(OsStr::new));
        args.extend([public.as_os_str(), OsStr::new("-r"), private.as_os_str()]);
        desk.run("tpm2_create", &args, secret)?;
        let read = |file: &Path| fs::read(file).map(|bytes| hex(&bytes)).map_err(|e| e.to_string());
        Ok(Closed {
            format: FORMAT,
            under: under.into(),
            public: read(&public)?,
            private: read(&private)?,
        })
    }

    /// Has the chip open what it closed. Another chip cannot.
    pub fn open(&self, closed: &Closed) -> Result<Vec<u8>, String> {
        if closed.format != FORMAT || !UNDER.contains(&closed.under.as_str()) {
            return Err("it was closed in a way this version does not know".into());
        }
        let desk = Desk::of(self)?;
        let (public, private, object) = (desk.file("public"), desk.file("private"), desk.file("object"));
        for (file, text) in [(&public, &closed.public), (&private, &closed.private)] {
            let bytes = unhex(text).ok_or("what was closed is damaged")?;
            fs::write(file, bytes).map_err(|e| e.to_string())?;
        }
        let parent = desk.parent(&closed.under)?;
        let mut args = vec![OsStr::new("-Q"), OsStr::new("-C"), parent.as_os_str(), OsStr::new("-u")];
        args.extend([public.as_os_str(), OsStr::new("-r"), private.as_os_str()]);
        args.extend([OsStr::new("-c"), object.as_os_str()]);
        desk.run("tpm2_load", &args, b"")?;
        desk.run(
            "tpm2_unseal",
            &[OsStr::new("-Q"), OsStr::new("-c"), object.as_os_str()],
            b"",
        )
    }
}

// ---- trying it, before anything rests on it

/// What was found out about the chip at this start.
static FOUND: OnceLock<String> = OnceLock::new();

/// What the last look found, in words; `None` while it is still looking.
pub fn found() -> Option<String> {
    FOUND.get().cloned()
}

/// A value closed at an earlier start, to be opened at this one. It is no
/// secret: it is here to see that the chip does what it has to.
#[derive(Serialize, Deserialize)]
struct Tried {
    /// Which start of the machine it was closed at.
    start: String,
    value: String,
    closed: Closed,
}

/// Looks at the chip once: whose it is, and whether it opens now what it
/// closed at an earlier start. It says what it found and decides nothing.
pub fn look(chip: &Chip, data: &Path) {
    let found = if chip.is_there() {
        tried(chip, &data.join("vault").join("chip-tried")).unwrap_or_else(|why| format!("it does not work: {why}"))
    } else {
        "none, or it is switched off in the firmware".into()
    };
    eprintln!("pipeosd: security chip: {found}");
    let _ = FOUND.set(found);
}

fn tried(chip: &Chip, kept: &Path) -> Result<String, String> {
    let desk = Desk::of(chip)?;
    let fixed = desk.run("tpm2_getcap", &[OsStr::new("properties-fixed")], b"")?;
    let maker = value_of(&String::from_utf8_lossy(&fixed), "TPM2_PT_MANUFACTURER").unwrap_or_else(|| "unknown".into());
    let start = fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?;
    let before: Option<Tried> = fs::read(kept).ok().and_then(|text| serde_json::from_slice(&text).ok());
    let (under, opened) = match before {
        Some(before) => {
            let value = unhex(&before.value).ok_or("the value kept to try it with is damaged")?;
            if !same_bytes(&chip.open(&before.closed)?, &value) {
                return Err("it opened something else than what was closed".into());
            }
            let when = if before.start == start {
                "at this start"
            } else {
                "at an earlier start"
            };
            (before.closed.under, format!("opened what it closed {when}"))
        }
        None => {
            let value = sealed::random().map_err(|e| e.to_string())?;
            let closed = chip.close(&value)?;
            let under = closed.under.clone();
            let tried = Tried {
                start,
                value: hex(&value),
                closed,
            };
            let text = serde_json::to_vec(&tried).map_err(|e| e.to_string())?;
            let mut file = fs::OpenOptions::new();
            file.write(true).create(true).truncate(true).mode(0o600);
            file.open(kept)
                .and_then(|mut file| file.write_all(&text).and_then(|()| file.sync_all()))
                .map_err(|e| format!("what it closed could not be kept: {e}"))?;
            (under, "closed a value, to be opened at the next start".into())
        }
    };
    let bits = if under.contains("aes256") { 256 } else { 128 };
    Ok(format!("TPM 2.0 made by {maker}, {bits} bits; {opened}"))
}

/// The value `tpm2_getcap` prints under a name.
fn value_of(printed: &str, name: &str) -> Option<String> {
    let mut lines = printed
        .lines()
        .skip_while(|line| line.trim_end_matches(':') != name)
        .skip(1);
    let value = lines
        .by_ref()
        .take_while(|line| line.starts_with(' '))
        .find_map(|line| line.trim().strip_prefix("value:"))?;
    let value: String = value
        .chars()
        .filter(char::is_ascii_graphic)
        .filter(|c| *c != '"')
        .collect();
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_makers_name_is_read_from_what_the_tool_prints() {
        let printed = "TPM2_PT_REVISION:\n  raw: 0xB7\n  value: 1.83\nTPM2_PT_MANUFACTURER:\n  raw: 0x494E5443\n  value: \"INTC\"\nTPM2_PT_VENDOR_STRING_1:\n  raw: 0x0\n  value: \"\"\n";
        assert_eq!(value_of(printed, "TPM2_PT_MANUFACTURER").as_deref(), Some("INTC"));
        assert_eq!(value_of(printed, "TPM2_PT_VENDOR_STRING_1"), None);
        assert_eq!(value_of(printed, "TPM2_PT_YEAR"), None);
    }
}
