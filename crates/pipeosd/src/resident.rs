//! The resident (#440): a box's own assistant, which stays. It is a job
//! the box keeps running, `resident`, there for as long as the assistant
//! and the board are both on. People write to the box on the board of its
//! group at pipe, and it does what they write, with one conversation for
//! each thread that it keeps in its own files.
//!
//! It is a job like another: its own user, the keys below, and no site
//! until an Owner said yes to it. What the old version ran as root, with
//! the whole box in its hands, runs inside those walls here.

use std::fs;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use door::Program;

use crate::working::Working;
use crate::{fetched, jobs};

/// The job's name, and what it is told its role is.
pub const JOB: &str = "resident";

const KEYS: [&str; 4] = [
    "ANTHROPIC_API_KEY",
    "CLAUDE_CODE_OAUTH_TOKEN",
    "GH_TOKEN",
    "PIPE_RELAY_TOKEN",
];

/// How long a button may take: fetching the assistant is the slowest.
const LONGEST: Duration = Duration::from_secs(1800);

/// The most of a page that is passed on: an answer through the door is one
/// line of at most [`door::MAX_FRAME`], and this leaves room to write it in.
const MOST: usize = door::MAX_FRAME / 3;

fn switch(state_dir: &Path) -> std::path::PathBuf {
    state_dir.join("resident-manages")
}

/// Whether an Owner let the resident manage this box.
pub fn manages(state_dir: &Path) -> bool {
    switch(state_dir).is_file()
}

/// Lets it, or no longer.
pub fn set_manages(state_dir: &Path, on: bool) -> Result<bool, String> {
    let done = if on {
        fs::write(switch(state_dir), "")
    } else {
        fs::remove_file(switch(state_dir)).or_else(|e| if manages(state_dir) { Err(e) } else { Ok(()) })
    };
    done.map(|()| on).map_err(|e| format!("that was not kept: {e}"))
}

/// Whether `uid` is the resident's user on a box whose resident may manage it.
pub fn is_managing(data: &Path, state_dir: &Path, uid: u32) -> bool {
    manages(state_dir) && jobs::role_of(data, JOB) == Some(Some(JOB.into())) && jobs::user(data, JOB) == Ok(uid)
}

/// Asks the dashboard for a page, or presses a button of one, at the socket
/// it keeps for this beside `door`. Only this program reaches it, and it
/// asks for whoever it found to be managing the box.
pub fn page(door: &Path, path: &str, form: Option<&str>) -> Result<String, String> {
    let plain = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_graphic());
    if !path.starts_with('/') || !plain(path) || form.is_some_and(|form| !form.is_empty() && !plain(form)) {
        return Err("that is not a page's path and what its form sends".into());
    }
    let at = door.parent().unwrap_or(Path::new(".")).join("buttons/sock");
    let asked = match form {
        None => format!("GET {path} HTTP/1.1\r\nHost: pipeos.local\r\n\r\n"),
        Some(form) => format!(
            "POST {path} HTTP/1.1\r\nHost: pipeos.local\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\n\r\n{form}",
            form.len()
        ),
    };
    let ask = || {
        let mut stream = UnixStream::connect(&at)?;
        stream.set_read_timeout(Some(LONGEST))?;
        stream.write_all(asked.as_bytes())?;
        let mut answer = Vec::new();
        stream.take(MOST as u64).read_to_end(&mut answer)?;
        Ok::<_, std::io::Error>(String::from_utf8_lossy(&answer).into_owned())
    };
    ask().map_err(|why| format!("the box's pages were not reached: {why}. They answer once the box is ready"))
}

fn script() -> String {
    format!(
        "{}\n{}",
        include_str!("roles/common.sh"),
        include_str!("roles/resident.sh")
    )
}

/// Makes the job agree with what is on: there, with pipeOS's script and
/// kept running, while the box has the assistant and the board; gone when
/// either is turned off. A job of that name that a person made is left.
pub fn settle(data: &Path, box_name: Option<&str>, working: &Working) -> Result<(), String> {
    let on = Program::ALL
        .iter()
        .all(|program| fetched::version(data, *program).is_some());
    let has = jobs::role_of(data, JOB);
    match (on, has.clone()) {
        (false, None | Some(None)) | (true, Some(None)) => Ok(()),
        (false, Some(Some(_))) => {
            jobs::set_role(data, JOB, has.flatten().as_deref(), None, false, &[])?;
            jobs::stop(data, JOB)?;
            jobs::remove(data, JOB, working)?;
            eprintln!("pipeosd: the assistant or the board is off, and this box's resident is gone with it");
            Ok(())
        }
        (true, has) => {
            let script = script();
            let same = has.is_some() && jobs::box_name_of(data, JOB).as_deref() == box_name;
            if same && jobs::script(data, JOB).is_ok_and(|kept| kept == script) {
                return Ok(());
            }
            jobs::set(data, JOB, &script, false)?;
            jobs::set_role(data, JOB, Some(JOB), box_name, true, &KEYS.map(String::from))?;
            eprintln!("pipeosd: this box has its resident assistant");
            // what ran until now was an older script, or knew another name
            jobs::stop(data, JOB)
        }
    }
}
