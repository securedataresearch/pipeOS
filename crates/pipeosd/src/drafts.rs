//! A task in words becomes a job (#387). An Owner says what a job should do,
//! which of the office's files it reads and what should come out; or, of a
//! job whose last run failed, asks the assistant to look at it. Both go the
//! same way:
//!
//! 1. The box writes down what would be sent ([`start`], [`fix`]). Nothing
//!    leaves it yet: the Owner reads the names first.
//! 2. [`send`]: a job of the assistant's own ([`WRITER`], with a job's user
//!    and limits) is given that and nothing else, and answers with a script.
//!    The box then runs the script itself ([`TRIAL`]), as a job's run is,
//!    without the assistant and with no site allowed.
//! 3. The Owner sees the script and what the trial made, and [`add`]s it as
//!    a job or [`forget`]s it. Until then there is no job, and a job that is
//!    to be changed is as it was.
//!
//! There is one at a time. What is written down is in the writer's folder,
//! root's, which the writer itself cannot read or change, and both jobs go
//! when the draft does.

use std::fs::{self, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, chown};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, TryLockError};
use std::time::{SystemTime, UNIX_EPOCH};

use door::{Draft, Trial};

use crate::working::Working;
use crate::{egress, fetched, jobs, results, state, team};

/// The job that writes the script, and the role it is counted under.
pub const WRITER: &str = "assistant-writes";
pub const ROLE: &str = "writer";
/// The job that tries it.
pub const TRIAL: &str = "assistant-tries";

/// Claude's own site: the one the writer reaches because an Owner pressed
/// the button that says so.
const CLAUDE: &str = "api.anthropic.com";
const KEYS: [&str; 2] = ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"];

/// The list of the box's programs, as a release tries them.
const TOOLBOX: &str = include_str!("../../../image/toolbox");

const LONGEST_TASK: usize = 4000;
const LONGEST_WANTED: usize = 2000;
const LONGEST_NOTE: usize = 2000;
const MOST_FILES: usize = 20;
/// The most of the office's files that is sent, all together.
const MOST_BYTES: u64 = 128 * 1024;
/// The most of an answer that is read, and of a run's output that is sent or
/// shown.
const MOST_ANSWER: u64 = 64 * 1024;
const OUTPUT: u64 = 8 * 1024;

/// Held while the assistant and the trial go on, and while a draft is made,
/// added or forgotten.
static BUSY: Mutex<()> = Mutex::new(());

/// Whether it is held for the assistant and the trial. Apart from [`BUSY`],
/// so that a page that only looks never makes a button fail.
static WORKING: AtomicBool = AtomicBool::new(false);

struct AtWork;

impl Drop for AtWork {
    fn drop(&mut self) {
        WORKING.store(false, Ordering::SeqCst);
    }
}

fn not_busy() -> Result<MutexGuard<'static, ()>, String> {
    match BUSY.try_lock() {
        Ok(held) => Ok(held),
        Err(TryLockError::Poisoned(held)) => Ok(held.into_inner()),
        Err(TryLockError::WouldBlock) => Err("the assistant is still working on the last one".into()),
    }
}

/// What an Owner typed.
pub struct New<'a> {
    pub name: &'a str,
    pub task: &'a str,
    pub wanted: &'a str,
    pub files: &'a [String],
}

fn kept_at(data: &Path) -> PathBuf {
    data.join("jobs").join(WRITER).join("draft")
}

fn read(data: &Path) -> Result<Option<Draft>, String> {
    let failed = |e: String| format!("what the assistant was asked cannot be read: {e}");
    match fs::read(kept_at(data)) {
        Ok(text) => serde_json::from_slice(&text)
            .map(Some)
            .map_err(|e| failed(e.to_string())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(failed(e.to_string())),
    }
}

fn keep(data: &Path, draft: &Draft) -> Result<(), String> {
    let at = kept_at(data);
    let beside = at.with_extension("new");
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&beside)?;
        file.write_all(&serde_json::to_vec(draft)?)?;
        file.sync_all()?;
        fs::rename(&beside, &at)
    };
    write().map_err(|e| format!("what the assistant was asked was not kept: {e}"))
}

/// The draft there is, with whether it is being worked on at this moment.
pub fn current(data: &Path) -> Result<Option<Draft>, String> {
    let busy = WORKING.load(Ordering::SeqCst);
    Ok(read(data)?.map(|mut draft| {
        draft.working = busy && draft.sent && !draft.done;
        draft
    }))
}

fn the_draft(data: &Path, id: u64) -> Result<Draft, String> {
    read(data)?
        .filter(|draft| draft.id == id)
        .ok_or_else(|| "that is not what the assistant was last asked: look again".into())
}

fn ready(data: &Path) -> Result<(), String> {
    if fetched::version(data, door::Program::Claude).is_none() {
        return Err("the assistant is off. An Owner turns it on, on the Secrets page".into());
    }
    if !jobs::keys(data).iter().any(|held| KEYS.contains(&held.as_str())) {
        return Err("this box has no Claude key. An Owner types it in, on the Secrets page".into());
    }
    Ok(())
}

/// Removes the two jobs, if they are the box's own.
fn remove_helpers(data: &Path, working: &Working) -> Result<(), String> {
    if jobs::role_of(data, WRITER) == Some(Some(ROLE.into())) {
        jobs::remove(data, WRITER, working)?;
    }
    if jobs::is_trial(data, TRIAL) {
        jobs::remove(data, TRIAL, working)?;
    }
    Ok(())
}

/// Forgets the draft there is, if any.
pub fn forget(data: &Path, working: &Working) -> Result<(), String> {
    let _busy = not_busy()?;
    remove_helpers(data, working)
}

/// Writes down what an Owner asks for a new job.
pub fn start(data: &Path, new: &New<'_>, by: &str, working: &Working) -> Result<(), String> {
    let _busy = not_busy()?;
    ready(data)?;
    let name = new.name;
    if !state::is_a_box_name(name) || [WRITER, TRIAL].contains(&name) {
        return Err(
            "a job's name is 1 to 63 letters a to z, digits and hyphens, with no spaces, and does not begin or \
             end with a hyphen"
                .into(),
        );
    }
    if jobs::role_of(data, name).is_some() {
        return Err(format!("there is a job {name} already"));
    }
    let typed = |text: &str, longest: usize, what: &str| {
        let text = text.replace("\r\n", "\n").trim().to_string();
        if text.is_empty() || text.len() > longest {
            Err(format!("{what} is 1 to {longest} characters"))
        } else {
            Ok(text)
        }
    };
    let task = typed(new.task, LONGEST_TASK, "the task")?;
    let wanted = typed(new.wanted, LONGEST_WANTED, "what should come out")?;
    let files = named(data, new.files)?;
    let mut prompt = asked_of_it();
    prompt += &format!("\nThe task:\n{task}\n\nWhat should come out:\n{wanted}\n");
    if files.is_empty() {
        prompt += "\nThe script reads none of the office's files.\n";
    }
    for (name, text) in &files {
        prompt += &format!("\n=== The office's file \"{name}\" ===\n{text}\n=== end of \"{name}\" ===\n");
    }
    let draft = Draft {
        name: name.into(),
        task,
        wanted,
        files: files.into_iter().map(|(name, _)| name).collect(),
        ..Draft::default()
    };
    make(data, draft, &prompt, by, working)
}

/// Writes down that the assistant is to look at a job whose last run failed.
pub fn fix(data: &Path, job: &str, by: &str, working: &Working) -> Result<(), String> {
    let _busy = not_busy()?;
    ready(data)?;
    match jobs::role_of(data, job) {
        None => return Err(format!("there is no job {job}")),
        Some(Some(_)) => return Err("the box writes this job's script itself".into()),
        Some(None) if jobs::is_trial(data, job) => return Err(format!("there is no job {job}")),
        Some(None) => {}
    }
    let why = jobs::history(working, job)
        .pop()
        .and_then(|last| last.problem)
        .ok_or("the last run of this job did not fail")?;
    let was = jobs::script(data, job)?;
    let printed = jobs::without_keys(data, &jobs::printed_end(data, job, OUTPUT));
    let mut prompt = asked_of_it();
    prompt += &format!(
        "\nThe job \"{job}\" is on the box already, and its last run did not work: {why}.\nPut the script right. \
         Change no more than that takes.\n\nWhat that run printed, at its end:\n{printed}\n\nThe script:\n{}\n",
        jobs::without_keys(data, &was)
    );
    let draft = Draft {
        name: job.into(),
        fix: true,
        was,
        why,
        printed,
        ..Draft::default()
    };
    make(data, draft, &prompt, by, working)
}

/// What the assistant is told before it is told the task.
fn asked_of_it() -> String {
    let programs: Vec<&str> = TOOLBOX
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_whitespace().nth(1))
        .collect();
    format!(
        "You write one shell script for a small office server. Somebody in the office, who knows no Linux, \
         has asked for a job. The box will run your script by itself, again and again, with no assistant and \
         nobody watching.\n\n\
         Rules for the script:\n\
         - Its first line is #!/bin/sh, and it is POSIX sh (busybox ash). It is at most 32 KB, and no line of \
         it is three backquotes.\n\
         - It runs as an ordinary user with no key and no password, and can install nothing.\n\
         - It reads the office's files in the folder \"$OFFICE\", by their names, and can change nothing there. \
         People change them between runs: do not copy what they hold into the script.\n\
         - What it makes for people goes into the folder \"$RESULTS\", which is empty at each start: plain \
         files, with names that do not begin with a dot.\n\
         - The folder it starts in is its own, and is kept between runs.\n\
         - It reaches no site unless an Owner allows that site later. Use none unless the task needs it.\n\
         - It ends with 0 only if it did what was asked. Otherwise it says why in plain words and ends with \
         another number.\n\
         These programs are on the box: {}.\n\n\
         Answer with two or three plain sentences that say what the script does, and then the whole script \
         between a line ```sh and a line ```. You cannot run it: the box tries it, so do not say that it works.\n",
        programs.join(" ")
    )
}

/// The office's files that were named, each with what it holds.
fn named(data: &Path, names: &[String]) -> Result<Vec<(String, String)>, String> {
    if names.len() > MOST_FILES {
        return Err(format!("name at most {MOST_FILES} files"));
    }
    let mut left = MOST_BYTES;
    let mut files = Vec::new();
    for name in names {
        if name.is_empty() || name.starts_with('.') || name.contains(|c: char| c == '/' || c.is_control()) {
            return Err("that is not one of the office's files".into());
        }
        // the folder is the dashboard's: no link is followed
        let bytes = read_plain(&data.join("files").join(name), left + 1)
            .map_err(|_| format!("the office's file {name} cannot be read"))?;
        left = left.checked_sub(bytes.len() as u64).ok_or_else(|| {
            format!(
                "the files named are more than {} KB together, which is more than is sent",
                MOST_BYTES / 1024
            )
        })?;
        let text = String::from_utf8(bytes)
            .ok()
            .filter(|text| !text.contains('\0'))
            .ok_or_else(|| format!("{name} is not a text file, such as .txt or .csv, and only those can be sent"))?;
        files.push((name.clone(), jobs::without_keys(data, &text)));
    }
    Ok(files)
}

/// A file that a user without privilege may have put anything in the place
/// of: no link is followed, and nothing is waited for.
fn read_plain(path: &Path, most: u64) -> io::Result<Vec<u8>> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other("it is not a file"));
    }
    let mut bytes = Vec::new();
    file.take(most).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// Makes the writer's job, with what it is to be given.
fn make(data: &Path, mut draft: Draft, prompt: &str, by: &str, working: &Working) -> Result<(), String> {
    for helper in [WRITER, TRIAL] {
        let ours = if helper == WRITER {
            jobs::role_of(data, helper) == Some(Some(ROLE.into()))
        } else {
            jobs::is_trial(data, helper)
        };
        if jobs::role_of(data, helper).is_some() && !ours {
            return Err(format!(
                "this box has a job named {helper}, which the assistant needs: remove it first"
            ));
        }
    }
    remove_helpers(data, working)?;
    let script = format!("{}\n{}", team::common_of_a_call(), include_str!("roles/writer.sh"));
    jobs::set(data, WRITER, &script, true)?;
    jobs::set_role(data, WRITER, Some(ROLE), None, false, &KEYS.map(String::from))?;
    jobs::set_egress(data, WRITER, &[CLAUDE.into()], None, by)?;
    let user = jobs::user(data, WRITER)?;
    let at = data.join("jobs").join(WRITER).join("files").join("prompt");
    let write = || -> io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).mode(0o400).open(&at)?;
        file.write_all(prompt.as_bytes())?;
        chown(&at, Some(user), Some(user))
    };
    write().map_err(|e| format!("what the assistant is given was not written: {e}"))?;
    draft.id = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_micros()).unwrap_or(0));
    keep(data, &draft)
}

/// Lets the writer reach a site it asked for, to be sent again.
pub fn allow(data: &Path, id: u64, site: &str, by: &str) -> Result<(), String> {
    let _busy = not_busy()?;
    let mut draft = the_draft(data, id)?;
    if !draft.asked.iter().any(|asked| asked == site) {
        return Err("the assistant did not ask for that site".into());
    }
    let mut sites = draft.sites.clone();
    sites.push(site.to_string());
    let mut hosts = vec![CLAUDE.to_string()];
    hosts.extend(sites.iter().cloned());
    jobs::set_egress(data, WRITER, &hosts, None, by)?;
    draft.sites = sites;
    draft.asked.retain(|asked| asked != site);
    (draft.sent, draft.done) = (false, false);
    keep(data, &draft)
}

/// Asks the assistant, and tries what it answers with.
pub fn send(data: &Path, id: u64, working: &Working, egress_test: &egress::TestOptions) -> Result<(), String> {
    let _busy = not_busy()?;
    ready(data)?;
    let mut draft = the_draft(data, id)?;
    if draft.done {
        return Err("the assistant has answered this already".into());
    }
    WORKING.store(true, Ordering::SeqCst);
    let _at_work = AtWork;
    draft.sent = true;
    (draft.script, draft.note, draft.problem, draft.tried) = (String::new(), String::new(), None, None);
    keep(data, &draft)?;
    let ran = jobs::run(data, WRITER, door::JOB_LIMIT, working, egress_test);
    // names of sites only: a refusal for another reason is no question
    draft.asked = jobs::last_refused(working, WRITER)
        .into_iter()
        .filter(|site| site != CLAUDE && !site.contains([' ', ':']) && !draft.sites.contains(site))
        .collect();
    match ran {
        Ok(jobs::Ran { code: Some(0), .. }) => {
            let answer = data.join("jobs").join(WRITER).join("files").join("answer");
            let answer = read_plain(&answer, MOST_ANSWER).unwrap_or_default();
            let (note, script) = script_in(&String::from_utf8_lossy(&answer));
            draft.note = note;
            match script.map(|script| door::check_script(&script).map(|()| script)) {
                Some(Ok(script)) => draft.script = script,
                Some(Err(why)) => draft.problem = Some(why),
                None => draft.problem = Some("the assistant answered without a script".into()),
            }
        }
        Ok(jobs::Ran { output, .. }) => {
            let said = output.lines().rev().find(|line| !line.trim().is_empty());
            draft.problem = Some(format!(
                "the assistant did not answer: {}",
                said.unwrap_or("it said nothing")
            ));
        }
        Err(why) => draft.problem = Some(why),
    }
    if !draft.script.is_empty() {
        match try_out(data, &draft.script, working, egress_test) {
            Ok(tried) => draft.tried = Some(tried),
            Err(why) => draft.problem = Some(format!("the script could not be tried: {why}")),
        }
    }
    draft.done = true;
    keep(data, &draft)
}

/// Runs the script as a job of its own, made new: no key, no site, and
/// without the assistant.
fn try_out(data: &Path, script: &str, working: &Working, egress_test: &egress::TestOptions) -> Result<Trial, String> {
    if jobs::is_trial(data, TRIAL) {
        jobs::remove(data, TRIAL, working)?;
    }
    jobs::set(data, TRIAL, script, true)?;
    jobs::set_trial(data, TRIAL)?;
    let ran = jobs::run(data, TRIAL, door::JOB_LIMIT, working, egress_test);
    // the run's own account of how it went, in words for a person
    let last = jobs::history(working, TRIAL).pop();
    let problem = match (&last, ran) {
        (Some(last), _) => last.problem.clone(),
        (None, Err(why)) => return Err(why),
        (None, Ok(_)) => None,
    };
    let run = last.map(|last| last.started).filter(|run| {
        results::folder(data)
            .join("tried")
            .join(TRIAL)
            .join(run.to_string())
            .is_dir()
    });
    Ok(Trial {
        problem,
        printed: jobs::printed_end(data, TRIAL, OUTPUT),
        run,
        refused: jobs::last_refused(working, TRIAL),
    })
}

/// The Owner's yes: the script is a job's from now on.
pub fn add(data: &Path, id: u64, by: &str, working: &Working) -> Result<(), String> {
    let _busy = not_busy()?;
    let draft = the_draft(data, id)?;
    // not before what the trial made is there to be seen
    if !draft.done || draft.tried.is_none() {
        return Err("there is no tried script to add".into());
    }
    if draft.fix && jobs::script(data, &draft.name)? != draft.was {
        return Err("the job's script was changed meanwhile: ask the assistant again".into());
    }
    // a new one has no schedule and is not trusted, as one an Owner typed
    jobs::set(data, &draft.name, &draft.script, !draft.fix)?;
    eprintln!("pipeosd: {by} took the assistant's script for the job {}", draft.name);
    remove_helpers(data, working)
}

/// The script in an answer, and what was said before it.
fn script_in(answer: &str) -> (String, Option<String>) {
    let lines: Vec<&str> = answer.lines().collect();
    let begins = (0..lines.len()).find(|at| {
        lines[*at].trim().starts_with("```") && lines.get(at + 1).is_some_and(|next| next.starts_with("#!"))
    });
    let (said, script) = match begins {
        Some(at) => {
            let inside = &lines[at + 1..];
            let end = inside.iter().position(|line| line.trim() == "```");
            (&lines[..at], end.map(|end| inside[..end].join("\n") + "\n"))
        }
        None => (&lines[..], None),
    };
    let said: String = said.join("\n").trim().chars().take(LONGEST_NOTE).collect();
    (said, script)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_is_the_block_that_begins_as_one_and_is_whole() {
        let answer = "It adds the hours.\n\n```sh\n#!/bin/sh\necho 1\n```\nRun it like this:\n```\nsh it\n```\n";
        let (said, script) = script_in(answer);
        assert_eq!(said, "It adds the hours.");
        assert_eq!(script.as_deref(), Some("#!/bin/sh\necho 1\n"));
        // cut off before its end, it is no script
        assert_eq!(script_in("```sh\n#!/bin/sh\nrm -r x").1, None);
        assert_eq!(script_in("I cannot do that."), ("I cannot do that.".into(), None));
    }
}
