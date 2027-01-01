//! Shutting the box down and restarting it when an Owner asks, with the
//! restart that stops in the firmware's settings
//! (`docs/boot-and-update.md` section 16).
//!
//! The firmware is asked through two of its own variables, which Linux shows
//! as files under `firmware/efi/efivars`: `OsIndicationsSupported` says
//! whether it can be asked at all, and the first bit of `OsIndications` asks
//! it, once: the firmware clears it when it has stopped in its settings.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use door::Power;

/// The firmware's own variables are under this id.
const GLOBAL: &str = "8be4df61-93ca-11d2-aa0d-00e098032b8c";
/// "Stop in your settings at the next start."
const TO_SETTINGS: u64 = 1;
/// Kept over a restart, and readable while starting and after: what the
/// firmware asks of a variable it is told something through.
const KEPT: u32 = 7;

const NO_WAY: &str = "this machine's firmware cannot be asked to stop in its settings. \
                      Restart it, and press the key its first screen names";

fn variable(sys_root: &Path, name: &str) -> PathBuf {
    sys_root.join("firmware/efi/efivars").join(format!("{name}-{GLOBAL}"))
}

/// A variable's number: four bytes say how it is kept, eight are the number.
fn number(file: &Path) -> Option<u64> {
    let all = fs::read(file).ok()?;
    Some(u64::from_le_bytes(all.get(4..12)?.try_into().ok()?))
}

/// Whether the firmware of this machine can be asked to stop in its
/// settings.
fn has_settings(sys_root: &Path) -> bool {
    number(&variable(sys_root, "OsIndicationsSupported")).is_some_and(|can| can & TO_SETTINGS != 0)
}

/// Linux marks a variable that exists as not to be changed, so that nothing
/// removes one by accident. The mark is taken off this one file; where there
/// is none to take off, the write that follows says what is wrong.
fn let_it_be_written(file: &Path) {
    if file.exists() {
        let _ = std::process::Command::new("chattr")
            .arg("-i")
            .arg(file)
            .stderr(std::process::Stdio::null())
            .status();
    }
}

/// Asks the firmware to stop in its settings at the next start.
fn ask_for_settings(sys_root: &Path) -> Result<(), String> {
    if !has_settings(sys_root) {
        return Err(NO_WAY.into());
    }
    let file = variable(sys_root, "OsIndications");
    let asked = number(&file).unwrap_or(0) | TO_SETTINGS;
    let mut all = KEPT.to_le_bytes().to_vec();
    all.extend_from_slice(&asked.to_le_bytes());
    let_it_be_written(&file);
    // one write: the firmware takes a variable whole or not at all
    fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(&file)
        .and_then(|mut open| open.write_all(&all))
        .map_err(|e| format!("the firmware did not take the request to stop in its settings: {e}"))
}

/// Does it. The answer to the asker is written first: the program that is
/// run only tells the box to begin.
pub fn go(how: Power, sys_root: &Path) -> Result<(), String> {
    let program = match how {
        Power::Off => "poweroff",
        Power::Restart => "reboot",
        Power::Firmware => {
            ask_for_settings(sys_root)?;
            "reboot"
        }
    };
    eprintln!("pipeosd: an Owner asked: the box {}", how.doing());
    match std::process::Command::new(program).status() {
        Ok(ended) if ended.success() => Ok(()),
        Ok(ended) => Err(format!("{program} said no: {ended}")),
        Err(e) => Err(format!("{program} could not be run: {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn firmware(name: &str, supported: Option<u64>) -> PathBuf {
        let root = std::env::temp_dir().join(format!("power-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("firmware/efi/efivars")).unwrap();
        if let Some(can) = supported {
            let mut all = 6u32.to_le_bytes().to_vec();
            all.extend_from_slice(&can.to_le_bytes());
            fs::write(variable(&root, "OsIndicationsSupported"), all).unwrap();
        }
        root
    }

    #[test]
    fn the_firmware_is_asked_only_when_it_says_it_can_be() {
        for (name, supported) in [("none", None), ("other", Some(4))] {
            let root = firmware(name, supported);
            assert_eq!(ask_for_settings(&root), Err(NO_WAY.into()));
            assert!(!variable(&root, "OsIndications").exists());
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn asking_keeps_what_else_was_asked_of_the_firmware() {
        let root = firmware("asked", Some(5));
        let file = variable(&root, "OsIndications");
        let mut before = KEPT.to_le_bytes().to_vec();
        before.extend_from_slice(&4u64.to_le_bytes());
        fs::write(&file, before).unwrap();
        ask_for_settings(&root).unwrap();
        assert_eq!(fs::read(&file).unwrap(), [7, 0, 0, 0, 5, 0, 0, 0, 0, 0, 0, 0]);
        fs::remove_dir_all(root).unwrap();
    }
}
