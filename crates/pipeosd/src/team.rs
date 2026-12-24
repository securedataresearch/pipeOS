//! A box's role in a team (#578) is a job the box keeps running: `team`.
//! pipeOS brings its script (`roles/`), and hands it the keys the role
//! needs. Everything else is a job's: its own user, and no site until an
//! Owner said yes to it.
//!
//! Which role a box has is in the member list (`docs/cluster.md` section
//! 16), so it can change on any box. [`settle`] makes the job agree with
//! it, and is called every few seconds.
//!
//! What a person asks the team for is typed on the coordinator's first
//! page and kept in `asked`, a folder of root's beside the job's files that
//! the job reads and cannot change.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use cluster::Role;
use door::TeamAsk;

use crate::jobs;
use crate::working::Working;

/// The job's name.
pub const JOB: &str = "team";

/// Where the runner serves what the team built, to the office.
pub const PORT: u16 = 8080;

/// The longest request, and how many are kept.
const LONGEST: usize = 4000;
const MOST: usize = 50;

/// What a box with this role runs.
pub fn script(role: Role) -> String {
    let part = match role {
        Role::Unknown => "",
        Role::Coordinator => include_str!("roles/coordinator.sh"),
        Role::Builder => include_str!("roles/builder.sh"),
        Role::Tester => include_str!("roles/tester.sh"),
        Role::Runner => include_str!("roles/runner.sh"),
        Role::TesterAndRunner => return format!("{}\n{}", common(), both()),
    };
    format!("{}\n{part}", common())
}

/// What every role's script begins with.
pub fn common() -> String {
    format!("{}\n{}", include_str!("roles/common.sh"), include_str!("roles/ask.sh"))
}

/// What a script begins with that only calls the assistant.
pub fn common_of_a_call() -> String {
    format!("#!/bin/sh\nset -u\n{}", include_str!("roles/ask.sh"))
}

/// The tester's script and the runner's as one: each is a `pass` that is
/// done again and again, and here a pass is the one and then the other.
fn both() -> String {
    let part = |script: &str, pass: &str| {
        let script = script.strip_suffix("work\n").unwrap_or(script);
        script.replacen("\npass() {", &format!("\n{pass}() {{"), 1)
    };
    format!(
        "{}{}pass() {{\n    tries\n    puts_out\n}}\nwork\n",
        part(include_str!("roles/tester.sh"), "tries"),
        part(include_str!("roles/runner.sh"), "puts_out")
    )
}

/// The keys a role is handed, of those the box holds.
fn keys(role: Role) -> Vec<String> {
    let names: &[&str] = match role {
        Role::Unknown => &[],
        Role::Coordinator => &["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN", "PIPE_RELAY_TOKEN"],
        Role::Builder | Role::Tester => &[
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "GH_TOKEN",
            "PIPE_RELAY_TOKEN",
        ],
        Role::Runner => &["GH_TOKEN", "PIPE_RELAY_TOKEN"],
        Role::TesterAndRunner => &[
            "ANTHROPIC_API_KEY",
            "CLAUDE_CODE_OAUTH_TOKEN",
            "GH_TOKEN",
            "PIPE_RELAY_TOKEN",
        ],
    };
    names.iter().map(|name| (*name).to_string()).collect()
}

fn asked_folder(data: &Path) -> PathBuf {
    data.join("jobs").join(JOB).join("asked")
}

/// Makes the box's job agree with its role: there with that role's script
/// and kept running, or gone.
pub fn settle(data: &Path, role: Option<Role>, box_name: Option<&str>, working: &Working) -> Result<(), String> {
    // a role this version does not know is no job: the box waits for its update
    let role = role.filter(|role| *role != Role::Unknown);
    job(data, role, box_name, working)?;
    port(matches!(role, Some(Role::Runner | Role::TesterAndRunner)))
}

/// Opens the runner's port to the office's network, or closes it: when it
/// is not as it should be, or not known to be, as after a start.
fn port(open: bool) -> Result<(), String> {
    static IS: Mutex<Option<bool>> = Mutex::new(None);
    let mut is = IS.lock().unwrap_or_else(PoisonError::into_inner);
    if *is == Some(open) {
        return Ok(());
    }
    let element = format!("{{ {PORT} }}");
    let change = |word: &str| {
        Command::new("nft")
            .args([word, "element", "inet", "pipeos", "tcp_open", &element])
            .stdin(Stdio::null())
            .output()
    };
    // closing what is closed is not a failure, and nothing is open at a start
    let done = match change(if open { "add" } else { "delete" }) {
        Ok(said) if said.status.success() || !open => Ok(()),
        Ok(said) => Err(String::from_utf8_lossy(&said.stderr).trim().to_string()),
        Err(e) => Err(e.to_string()),
    };
    match done {
        Ok(()) => {
            *is = Some(open);
            Ok(())
        }
        Err(why) => Err(format!("port {PORT} was not opened to the office: {why}")),
    }
}

fn job(data: &Path, role: Option<Role>, box_name: Option<&str>, working: &Working) -> Result<(), String> {
    let has = jobs::role_of(data, JOB);
    match (role, has.clone()) {
        (None, None | Some(None)) => Ok(()),
        (Some(_), Some(None)) => {
            Err("this box has a job named team that is not the team's: remove it, and the role's job is made".into())
        }
        (None, Some(Some(_))) => {
            // its run ends first; until it has, this is tried again
            jobs::set_role(data, JOB, has.flatten().as_deref(), None, false, &[])?;
            jobs::stop(data, JOB)?;
            jobs::remove(data, JOB, working)?;
            eprintln!("pipeosd: this box has no role in the team any more, and its job is removed");
            Ok(())
        }
        (Some(role), has) => {
            let script = script(role);
            let same =
                has.flatten().as_deref() == Some(role.name()) && jobs::box_name_of(data, JOB).as_deref() == box_name;
            if same && jobs::script(data, JOB).is_ok_and(|kept| kept == script) {
                return Ok(());
            }
            jobs::set(data, JOB, &script, false)?;
            jobs::set_role(data, JOB, Some(role.name()), box_name, true, &keys(role))?;
            let user = jobs::user(data, JOB)?;
            jobs::directory(&asked_folder(data), 0, user, 0o750).map_err(|e| e.to_string())?;
            eprintln!("pipeosd: this box is the team's {} now", role.name());
            // what ran until now was another role's, or an older script
            jobs::stop(data, JOB)
        }
    }
}

/// Whether it is `owner/name`, as GitHub has it.
fn is_a_repository(text: &str) -> bool {
    let part = |part: &str| {
        (1..=100).contains(&part.len())
            && !part.starts_with(['.', '-'])
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    };
    text.split_once('/')
        .is_some_and(|(owner, name)| part(owner) && part(name))
}

/// Whether it is a branch's name, and nothing a shell or git would read as
/// anything else.
fn is_a_branch(text: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || "_.-/".contains(c);
    text.len() <= 100
        && text.starts_with(|c: char| c.is_ascii_alphanumeric())
        && text.chars().all(plain)
        && !text.contains("..")
        && !text.contains("//")
        && !text.ends_with(['/', '.'])
        && !text.ends_with(".lock")
}

/// Where a request's work goes, and who merges it.
pub struct How<'a> {
    /// The repository at GitHub.
    pub repository: &'a str,
    /// The branch, or empty for the repository's main one.
    pub branch: &'a str,
    /// Whether a person merges, and not the tester.
    pub person_merges: bool,
}

/// Keeps what a person asks the team for, where the coordinator finds it.
pub fn ask(data: &Path, text: &str, how: &How, by: &str) -> Result<(), String> {
    let (repository, branch) = (how.repository, how.branch.trim());
    if jobs::role_of(data, JOB).flatten().as_deref() != Some(Role::Coordinator.name()) {
        return Err("this box is not the team's coordinator".into());
    }
    let text = text.trim();
    if text.is_empty() || text.len() > LONGEST {
        return Err(format!("what the team is asked is 1 to {LONGEST} characters"));
    }
    if !is_a_repository(repository) {
        return Err("a repository is written as GitHub has it: owner/name".into());
    }
    if !branch.is_empty() && !is_a_branch(branch) {
        return Err("a branch is written as git has it, in letters, digits and . _ - /".into());
    }
    let folder = asked_folder(data);
    let user = jobs::user(data, JOB)?;
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |now| now.as_secs());
    let before = asked(data);
    let number = before.iter().filter(|one| one.at == at).count();
    let one = TeamAsk {
        id: format!("{at}-{number}"),
        at,
        by: by.into(),
        text: text.into(),
        repository: repository.into(),
        branch: branch.into(),
        person_merges: how.person_merges,
    };
    let write = || -> io::Result<()> {
        let beside = folder.join(".new");
        fs::write(&beside, serde_json::to_string(&one).unwrap_or_default())?;
        std::os::unix::fs::chown(&beside, Some(0), Some(user))?;
        fs::set_permissions(&beside, fs::Permissions::from_mode(0o640))?;
        fs::File::open(&beside)?.sync_all()?;
        fs::rename(&beside, folder.join(format!("{}.json", one.id)))
    };
    write().map_err(|e| format!("what was asked was not kept: {e}"))?;
    eprintln!("pipeosd: {by} asked the team for something in {repository}");
    // the oldest go, so that the folder does not grow for ever
    for old in before.iter().rev().skip(MOST - 1) {
        let _ = fs::remove_file(folder.join(format!("{}.json", old.id)));
    }
    Ok(())
}

/// What the team was asked, the newest first.
pub fn asked(data: &Path) -> Vec<TeamAsk> {
    let Ok(entries) = fs::read_dir(asked_folder(data)) else {
        return Vec::new();
    };
    let mut asked: Vec<TeamAsk> = entries
        .flatten()
        .filter(|entry| entry.path().extension().is_some_and(|end| end == "json"))
        .filter_map(|entry| serde_json::from_slice(&fs::read(entry.path()).ok()?).ok())
        .collect();
    asked.sort_by(|a: &TeamAsk, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_repository_is_an_owner_and_a_name_and_nothing_a_shell_would_read() {
        for good in ["sam/shop", "Acme-Co/web.site_2"] {
            assert!(is_a_repository(good), "{good}");
        }
        for bad in [
            "shop",
            "sam/",
            "/shop",
            "sam/shop/x",
            "sam/sh op",
            "sam/$(id)",
            "../x",
            "sam/-rf",
            "a/b;c",
        ] {
            assert!(!is_a_repository(bad), "{bad}");
        }
    }

    #[test]
    fn a_branch_is_a_name_and_nothing_a_shell_or_git_would_read_as_more() {
        for good in ["next", "release/2026.12", "fix_one-two.3"] {
            assert!(is_a_branch(good), "{good}");
        }
        for bad in ["", "-f", "a b", "a..b", "a//b", "a/", "$(id)", "a;b", "x.lock", "a:b"] {
            assert!(!is_a_branch(bad), "{bad}");
        }
    }

    #[test]
    fn every_role_has_a_script_that_begins_as_a_script() {
        for role in Role::EVERY {
            let script = script(role);
            assert!(script.starts_with("#!/bin/sh\n"), "{}", role.name());
            // one pass, done again and again: the third box of three has
            // the tester's and the runner's in it
            assert_eq!(script.matches("\npass() {").count(), 1, "{}", role.name());
            assert!(script.ends_with("\nwork\n"), "{}", role.name());
            assert!(script.len() < 32 * 1024);
        }
    }
}
