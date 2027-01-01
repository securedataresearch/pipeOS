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
use std::time::{SystemTime, UNIX_EPOCH};

use crypto::password::{hex, token};
use crypto::sha256;
use door::{PassNow, PassShown};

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
        // and no machine comes in by a pass of a box it cannot start from
        let _ = fs::remove_file(pass_file(state_dir));
    }
    again().map_err(|why| {
        format!(
            "the switch is {}, and the box did not {} machines: {why}",
            if on { "on" } else { "off" },
            if on { "begin to start" } else { "stop starting" }
        )
    })?;
    eprintln!(
        "pipeosd: machines that have no disk {} start from this box",
        if on { "may" } else { "may no longer" }
    );
    Ok(on)
}

/// Has the service start again, to find the switch and the pass as they are.
fn again() -> Result<(), String> {
    let ran = Command::new("rc-service")
        .args([SERVICE, "restart"])
        .stdin(Stdio::null())
        .output();
    match ran {
        Ok(said) if said.status.success() => Ok(()),
        Ok(said) => {
            let why = String::from_utf8_lossy(&said.stderr);
            Err(why.lines().last().unwrap_or("the service failed").trim().to_string())
        }
        Err(e) => Err(e.to_string()),
    }
}

// ---- a pass (#746)
//
// With a pass, a machine with no disk that starts from this box joins
// without an Owner's yes for it, as a machine that only works, and leaves at
// the pass's end. The pass is a word the service hands out with the start
// (`pipeos.pass=`, in the menu the machine fetches), so whatever starts from
// this box while it holds has it: what bounds a pass is its number of
// machines, its time, and that such a machine is given work and nothing
// else. It is kept as four lines: the word, how many machines, how many came
// in, and when it ends.

/// The most machines one pass lets in, and the most hours it holds.
pub const MOST_MACHINES: u32 = 100;
pub const MOST_HOURS: u32 = 72;

fn pass_file(state_dir: &Path) -> PathBuf {
    state_dir.join("netboot").join("pass")
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

struct Pass {
    word: String,
    now: PassNow,
}

fn kept(state_dir: &Path) -> Option<Pass> {
    let text = fs::read_to_string(pass_file(state_dir)).ok()?;
    let mut lines = text.lines();
    let word = lines.next()?.to_string();
    let mut number = || lines.next()?.parse::<u64>().ok();
    let (machines, used, until) = (number()?, number()?, number()?);
    let now = PassNow {
        machines: u32::try_from(machines).ok()?,
        used: u32::try_from(used).ok()?,
        until,
    };
    Some(Pass { word, now })
}

fn keep(state_dir: &Path, pass: &Pass) -> Result<(), String> {
    let file = pass_file(state_dir);
    let said = |e: std::io::Error| format!("the pass was not kept: {e}");
    fs::create_dir_all(file.parent().ok_or("the saved state has no place for it")?).map_err(said)?;
    let PassNow { machines, used, until } = pass.now;
    fs::write(&file, format!("{}\n{machines}\n{used}\n{until}\n", pass.word)).map_err(said)
}

/// The pass that holds, if one does.
pub fn pass(state_dir: &Path) -> Option<PassNow> {
    kept(state_dir).map(|pass| pass.now).filter(|pass| pass.until > now())
}

/// Makes a pass, in place of any there was, and has the service hand it out.
pub fn make_pass(state_dir: &Path, machines: u32, hours: u32) -> Result<PassNow, String> {
    if !(1..=MOST_MACHINES).contains(&machines) {
        return Err(format!("a pass is for 1 to {MOST_MACHINES} machines"));
    }
    if !(1..=MOST_HOURS).contains(&hours) {
        return Err(format!("a pass holds for 1 to {MOST_HOURS} hours"));
    }
    if !is_on(state_dir) {
        return Err("machines do not start from this box: switch that on first".into());
    }
    let pass = Pass {
        word: token().map_err(|e| e.to_string())?,
        now: PassNow {
            machines,
            used: 0,
            until: now() + u64::from(hours) * 3600,
        },
    };
    keep(state_dir, &pass)?;
    again().map_err(|why| format!("the pass is made, and the box does not hand it out: {why}"))?;
    eprintln!("pipeosd: a pass for {machines} machines, for {hours} hours");
    Ok(pass.now)
}

/// Ends the pass now. The machines it let in stay until its time.
pub fn end_pass(state_dir: &Path) -> Result<(), String> {
    match fs::remove_file(pass_file(state_dir)) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("the pass was not ended: {e}")),
    }
    eprintln!("pipeosd: the pass is ended");
    if is_on(state_dir) {
        again().map_err(|why| format!("the pass is ended, and the box may still hand it out: {why}"))?;
    }
    Ok(())
}

fn proof(word: &str, tied: &str) -> String {
    hex(&sha256(
        &[b"pipeos-pass", word.as_bytes(), b" ", tied.as_bytes()].concat(),
    ))
}

/// What this machine shows for the pass it was started with, if any.
pub fn shown(command_line: &Path, tied: &str) -> Option<String> {
    let line = fs::read_to_string(command_line).ok()?;
    let word = line
        .split_whitespace()
        .find_map(|word| word.strip_prefix("pipeos.pass="))?;
    Some(proof(word, tied))
}

/// Whether what a machine showed is of this box's pass, and the pass has a
/// place left: then when the pass ends. Nothing is counted yet.
pub fn lets_in(state_dir: &Path, shown: &PassShown) -> Result<u64, String> {
    let pass = kept(state_dir)
        .filter(|pass| pass.now.until > now())
        .ok_or("this box has no pass that holds")?;
    if proof(&pass.word, &shown.tied) != shown.proof {
        return Err("that machine does not have this box's pass".into());
    }
    if pass.now.used >= pass.now.machines {
        return Err("the pass has let in as many machines as it was made for".into());
    }
    Ok(pass.now.until)
}

/// Counts one machine that came in by the pass.
pub fn count(state_dir: &Path) -> Result<(), String> {
    let mut pass = kept(state_dir).ok_or("this box has no pass")?;
    pass.now.used += 1;
    keep(state_dir, &pass)
}
