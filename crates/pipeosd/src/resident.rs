//! The resident (#440): a box's own assistant, which stays. It is a job
//! the box keeps running, `resident`, there for as long as the assistant
//! and the board are both on. People write to the box on the board of its
//! group at pipe, and it does what they write, with one conversation for
//! each thread that it keeps in its own files.
//!
//! It is a job like another: its own user, the keys below, and no site
//! until an Owner said yes to it. What the old version ran as root, with
//! the whole box in its hands, runs inside those walls here.

use std::path::Path;

use door::Program;

use crate::working::Working;
use crate::{fetched, jobs};

/// The job's name, and what it is told its role is.
pub const JOB: &str = "resident";

const KEYS: [&str; 3] = ["ANTHROPIC_API_KEY", "GH_TOKEN", "PIPE_RELAY_TOKEN"];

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
            jobs::set(data, JOB, &script)?;
            jobs::set_role(data, JOB, Some(JOB), box_name, true, &KEYS.map(String::from))?;
            eprintln!("pipeosd: this box has its resident assistant");
            // what ran until now was an older script, or knew another name
            jobs::stop(data, JOB)
        }
    }
}
