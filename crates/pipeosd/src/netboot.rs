//! Starting machines that have no disk from this box, over the network
//! (#715, docs/boot-and-update.md section 15).
//!
//! Off until an Owner switches it on. What is kept here is that one word, as
//! an empty file; the service `pipeos-netboot` in the image looks for it at
//! each start, and only with it answers a machine that asks the network
//! where to start from, and hands out what the machine then fetches.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const SERVICE: &str = "pipeos-netboot";

fn file(state_dir: &Path) -> PathBuf {
    state_dir.join("netboot").join("on")
}

/// Whether this machine itself was started that way: the start-up image was
/// told that there is no disk (`pipeos.kind=net`, image/startup/init).
pub fn has_no_disk(command_line: &Path) -> bool {
    fs::read_to_string(command_line).is_ok_and(|line| line.split_whitespace().any(|word| word == "pipeos.kind=net"))
}

/// Whether an Owner has let machines start from this box.
pub fn is_on(state_dir: &Path) -> bool {
    file(state_dir).exists()
}

/// Switches it on or off, and has the service start again to find it so.
pub fn set(state_dir: &Path, on: bool) -> Result<bool, String> {
    let file = file(state_dir);
    let said = |e: std::io::Error| format!("the switch was not kept: {e}");
    if on {
        fs::create_dir_all(file.parent().ok_or("the saved state has no place for it")?).map_err(said)?;
        fs::write(&file, "").map_err(said)?;
    } else {
        match fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(said(e)),
        }
    }
    let not_again = |why: &str| {
        format!(
            "the switch is {}, and the box did not {} machines: {why}",
            if on { "on" } else { "off" },
            if on { "begin to start" } else { "stop starting" }
        )
    };
    let ran = Command::new("rc-service")
        .args([SERVICE, "restart"])
        .stdin(Stdio::null())
        .output();
    match ran {
        Ok(said) if said.status.success() => {}
        Ok(said) => {
            let why = String::from_utf8_lossy(&said.stderr);
            return Err(not_again(why.lines().last().unwrap_or("the service failed").trim()));
        }
        Err(e) => return Err(not_again(&e.to_string())),
    }
    eprintln!(
        "pipeosd: machines that have no disk {} start from this box",
        if on { "may" } else { "may no longer" }
    );
    Ok(on)
}
