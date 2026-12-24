//! The machine's security chip, a TPM 2.0 (#439): it works out a secret
//! that no other machine can, with nobody present.
//!
//! The chip holds a seed that it never gives away. It makes a key from that
//! seed, and with the key it answers a question: 256 random bits that are
//! kept in the clear beside what the secret opens. The answer is the secret,
//! 256 bits again. The same chip gives the same answer to the same question
//! for as long as it is not cleared.
//!
//! **So nothing that holds the secret is written anywhere**, not even
//! closed. The usual way, a secret closed by the chip and kept on the disk,
//! is as strong as what the chip closes with, and the chips in our boxes
//! (Infineon) close with AES-128 alone. This way is HMAC with SHA-256, which
//! every TPM 2.0 has, and keeps the strength of the key it is for.
//!
//! The chip is asked through Alpine's `tpm2-tools`, and answers on their
//! standard output. What they keep between two steps is in a folder in
//! memory that is root's alone, and gone after.

use std::ffi::OsStr;
use std::fs::{self, DirBuilder};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

use crypto::password::{self, hex};
use serde::{Deserialize, Serialize};

/// The chip's name under `/dev`, as the kernel offers it to several askers
/// at once.
const DEVICE: &str = "tpmrm0";

/// The format of a question, and how it is answered.
const FORMAT: u32 = 1;
const ALGORITHM: &str = "tpm2-hmac-sha256";

/// What the chip is asked. It is no secret: without the chip it is worth
/// nothing.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Question {
    format: u32,
    algorithm: String,
    /// 256 random bits, in hexadecimal.
    salt: String,
}

impl Question {
    /// One that was never asked before.
    pub fn new() -> Result<Self, String> {
        Ok(Self {
            format: FORMAT,
            algorithm: ALGORITHM.into(),
            salt: password::token().map_err(|e| e.to_string())?,
        })
    }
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

    /// The chip's answer: 256 bits that no other chip gives.
    pub fn answer(&self, question: &Question) -> Result<Vec<u8>, String> {
        if question.format != FORMAT || question.algorithm != ALGORITHM {
            return Err("it is asked in a way this version does not know".into());
        }
        let desk = self.desk()?;
        let key = desk.file("key");
        // the key stays in the chip, belongs to it alone, and asks for no
        // password, so that nobody has to be there when the box starts
        let attributes = "fixedtpm|fixedparent|sensitivedataorigin|userwithauth|noda|sign";
        let mut args = ["-Q", "-C", "o", "-g", "sha256", "-G", "hmac", "-a", attributes, "-c"]
            .map(OsStr::new)
            .to_vec();
        args.push(key.as_os_str());
        desk.run("tpm2_createprimary", &args, b"")?;
        // longer than a chip takes in one piece: taking it in several is
        // what every chip has to be able to do, and in one is not
        let asked = format!("pipeOS {ALGORITHM} {}\n", question.salt).repeat(32);
        let answer = desk.run("tpm2_hmac", &[OsStr::new("-c"), key.as_os_str()], asked.as_bytes())?;
        if answer.len() != 32 {
            return Err(format!("the chip answered with {} bytes and not 32", answer.len()));
        }
        Ok(answer)
    }
}

// ---- trying it, before anything rests on it

/// What was found out about the chip at this start.
static FOUND: OnceLock<String> = OnceLock::new();

/// What the last look found, in words; `None` while it is still looking.
pub fn found() -> Option<String> {
    FOUND.get().cloned()
}

/// A question answered at an earlier start, and its answer, which opens
/// nothing: it is here to see that the chip does what it has to.
#[derive(Serialize, Deserialize)]
struct Tried {
    /// Which start of the machine that was.
    start: String,
    question: Question,
    answer: String,
}

/// Looks at the chip once: whose it is, and whether it answers now as it
/// did at an earlier start. It says what it found and decides nothing.
pub fn look(chip: &Chip, data: &Path) {
    let found = if chip.is_there() {
        tried(chip, &data.join("vault").join("chip-answered")).unwrap_or_else(|why| format!("it does not work: {why}"))
    } else {
        "none, or it is switched off in the firmware".into()
    };
    eprintln!("pipeosd: security chip: {found}");
    let _ = FOUND.set(found);
}

fn tried(chip: &Chip, kept: &Path) -> Result<String, String> {
    let fixed = chip
        .desk()?
        .run("tpm2_getcap", &[OsStr::new("properties-fixed")], b"")?;
    let maker = value_of(&String::from_utf8_lossy(&fixed), "TPM2_PT_MANUFACTURER").unwrap_or_else(|| "unknown".into());
    let start = fs::read_to_string("/proc/sys/kernel/random/boot_id").map_err(|e| e.to_string())?;
    let before: Option<Tried> = fs::read(kept).ok().and_then(|text| serde_json::from_slice(&text).ok());
    let what = if let Some(before) = before {
        if hex(&chip.answer(&before.question)?) != before.answer {
            return Err("it does not answer as it did at an earlier start".into());
        }
        if before.start == start {
            "it answers"
        } else {
            "it answers as it did at an earlier start"
        }
    } else {
        let question = Question::new()?;
        let answer = hex(&chip.answer(&question)?);
        let text = serde_json::to_vec(&Tried {
            start,
            question,
            answer,
        })
        .map_err(|e| e.to_string())?;
        let mut file = fs::OpenOptions::new();
        file.write(true).create(true).truncate(true).mode(0o600);
        file.open(kept)
            .and_then(|mut file| file.write_all(&text).and_then(|()| file.sync_all()))
            .map_err(|e| format!("what it answered could not be kept: {e}"))?;
        "it answers, and is asked the same at the next start"
    };
    Ok(format!("TPM 2.0 made by {maker}, 256 bits; {what}"))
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
