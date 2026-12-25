//! Jobs, each run as a user of its own and never as root (#438).
//!
//! On the data volume:
//!
//! ```text
//! state/            root's alone
//! vault/            root's alone
//! certificate/      the dashboard's alone (the one user pipeosd answers)
//! jobs/             can be passed through, not listed
//!   NAME/           root's; the job may look in and change nothing
//!     run           what the job runs
//!     output        what it last printed; the job cannot open it
//!     last-started  when it last started, in seconds since 1970
//!     plan          when it runs by itself, and whether it is trusted
//!     files/        the job's own, and no other job's
//!     results/      the job's own, and empty at each start: what it leaves
//!                   here is for people (`results.rs`)
//! results/          what is for people, where no job can reach it
//! files/            the dashboard's: what people put on the box. A job reads
//!                   it at `$OFFICE` and can change nothing there
//! bin/              the dashboard's alone: what people deleted
//! ```
//!
//! What one job keeps of this has a largest size ([`room_of`]): its folder,
//! and what it left in `results/`. The box measures that before a run, during
//! it and after it, and stops a job that is over. It deletes nothing.
//!
//! The user number of a job is the owner of its `files`. There is no second
//! record of it that could disagree. The rules for what a job may be are
//! #386's; this is only how one is kept apart from everything else.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt, chown};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use door::{EgressPolicy, EgressSummary, Job, JobRun, When};
use serde::{Deserialize, Serialize};

use crate::working::Working;
use crate::{egress, results, usage, when};

/// The most jobs a box has, so that all of them fit in one answer.
const MOST_JOBS: usize = 50;

/// How many of its last runs a job is shown with.
const RUNS_SHOWN: usize = 5;

/// The largest file a job can write, in bytes. How much it keeps in all is
/// held by [`room_of`].
const LARGEST_FILE: u64 = 64 * 1024 * 1024;

/// And on a box with build tools: a program built for testing, with what a
/// debugger reads, is larger than that (pipeOS's own are 57 MB, 2026-12-23).
const LARGEST_BUILT_FILE: u64 = 1024 * 1024 * 1024;

/// The most one job keeps on the data volume, over all its runs, when it is
/// not told otherwise; and what a role of the box's own keeps, which checks
/// out repositories and builds them (one checkout of pipeOS with one build
/// was 1.7 GB, 2026-12-24).
const ROOM: u64 = 2 * 1024 * 1024 * 1024;
const ROLE_ROOM: u64 = 20 * 1024 * 1024 * 1024;

/// What a job keeps is measured again this long after the last time, or
/// later: a measurement that took long is waited after for this many times as
/// long, so that measuring is never more than a hundredth of the time.
const MEASURE_EVERY: Duration = Duration::from_secs(2);
const MEASURE_SHARE: u32 = 100;

/// How long a job that is kept running, and keeps too much, is left before it
/// is tried again.
const FULL_PAUSE: Duration = Duration::from_secs(10 * 60);

/// How many processes a job has at once.
const MOST_PROCESSES: u32 = 512;

/// The most sites one job may be allowed, and how long their names may be
/// together: every job's are in the answer that lists the jobs.
const MOST_HOSTS: usize = 20;
const LONGEST_SITES: usize = 1000;

/// How much of what a run did on the network is in the list of jobs: the
/// site it sent most to, by name, and the first of its refusals. Of the
/// last run it is the first four: the first page asks an Owner about each,
/// and a role in a team needs that many sites before it can do anything
/// (#578). All of it is in the job's history, and beside its results.
const SITES_SHOWN: usize = 1;
const REFUSALS_SHOWN: usize = 1;
const LAST_REFUSALS_SHOWN: usize = 4;
const NAME_SHOWN: usize = 40;
const MIN_EGRESS_BYTES: u64 = 1024;
const MAX_EGRESS_BYTES: u64 = 500 * 1024 * 1024;

/// Held while a job is made, changed or removed: two new ones must not be
/// given the same user.
static ONE: Mutex<()> = Mutex::new(());

/// What a job's `plan` says. A field that another version added is no
/// reason not to run it.
#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Plan {
    when: Option<When>,
    /// When that was set: a time that was before it is not caught up with.
    since: u64,
    trusted: bool,
    /// What is approved goes among the office's files too.
    to_files: bool,
    egress: EgressPolicy,
    /// Started again each time it ends (#578).
    kept: bool,
    /// The keys it is handed, by name.
    keys: Vec<String>,
    /// The site each of them was given for, by name (`egress::keyed`). One
    /// that was given before this was kept is for the site it is for now.
    sites: BTreeMap<String, String>,
    /// The role in a team whose job this is, if it is one (`team.rs`).
    role: Option<String>,
    /// For a role's job: what the box is called, which is its address.
    box_name: Option<String>,
    /// The most it keeps, in bytes, if it is told otherwise than [`room_of`]
    /// would have it.
    room: Option<u64>,
    /// It tries a script nobody has added yet (`drafts.rs`): without the
    /// assistant, and what it leaves is for the Owner who looks at it.
    trial: bool,
}

/// Whether it is a job the box made to write or try a script, which nobody
/// has added: it is not one of the box's jobs, and is in no list of them.
fn is_a_helper(plan: &Plan) -> bool {
    plan.trial || plan.role.as_deref() == Some(crate::drafts::ROLE)
}

/// How long after it last started a job that is kept running is started
/// again: one that ends at once must not spin.
const KEPT_PAUSE: u64 = 15;

/// The user numbers jobs are given, above every number the image uses.
const FIRST_USER: u32 = 10_000;
const LAST_USER: u32 = 59_999;

/// How much of what a job printed is given back: the end of it. One byte can
/// take six in an answer, and an answer must fit in [`door::MAX_FRAME`].
const OUTPUT_SHOWN: u64 = 8 * 1024;

/// Makes the directories of the data volume and closes each to everyone but
/// the one it is for. Done at every start, and again before a job runs, so
/// that no job starts beside an open directory.
pub fn close_directories(data: &Path, state: &Path, dashboard: u32) -> Result<(), String> {
    let (vault, certificate, jobs) = (data.join("vault"), data.join("certificate"), data.join("jobs"));
    let results = results::folder(data);
    let (office, bin) = (data.join("files"), data.join("bin"));
    let kept = door::Program::ALL.map(|program| crate::fetched::folder(data, program));
    let fetched = door::Program::ALL.map(|program| crate::fetched::incoming(data, program));
    let image = crate::updating::incoming(data);
    let (tools, tools_fetched) = (crate::tools::folder(data), crate::tools::incoming(data));
    for (dir, owner, group, mode) in [
        (state, 0, 0, 0o700),
        (vault.as_path(), 0, 0, 0o700),
        (certificate.as_path(), dashboard, dashboard, 0o700),
        (jobs.as_path(), 0, 0, 0o711),
        (results.as_path(), 0, dashboard, 0o750),
        // what people put on the box: a job reads it, and never sees what
        // was deleted (#521)
        (office.as_path(), dashboard, dashboard, 0o755),
        (bin.as_path(), dashboard, dashboard, 0o700),
        // the assistant's program and the board's: fetched by the
        // dashboard's user, kept by root, run by any job (#578)
        (kept[0].as_path(), 0, 0, 0o755),
        (fetched[0].as_path(), dashboard, dashboard, 0o700),
        (kept[1].as_path(), 0, 0, 0o755),
        (fetched[1].as_path(), dashboard, dashboard, 0o700),
        // the build tools, the same way (#440)
        (tools.as_path(), 0, 0, 0o755),
        (tools_fetched.as_path(), dashboard, dashboard, 0o700),
        // a new version's image, fetched by the dashboard's user and read
        // by root, which checks it (#376)
        (image.parent().unwrap_or(data), 0, 0, 0o755),
        (image.as_path(), dashboard, dashboard, 0o700),
    ] {
        directory(dir, owner, group, mode).map_err(|e| format!("{} cannot be closed to others: {e}", dir.display()))?;
    }
    Ok(())
}

/// A directory with this owner, group and mode, made if it is not there.
pub fn directory(dir: &Path, owner: u32, group: u32, mode: u32) -> io::Result<()> {
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let found = fs::symlink_metadata(dir)?;
    if !found.is_dir() {
        return Err(io::Error::other("it is not a directory"));
    }
    if (found.uid(), found.gid()) != (owner, group) {
        chown(dir, Some(owner), Some(group))?;
    }
    if found.mode() & 0o7777 != mode {
        fs::set_permissions(dir, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

/// Gives a job what it runs. A new job gets its folder and its user. One
/// that is meant as new does not take the place of one that is there.
pub fn set(data: &Path, name: &str, script: &str, new: bool) -> Result<(), String> {
    door::check_script(script)?;
    // what a browser sends has other line ends, and the first line would
    // name a program that is not there
    let script = &script.replace("\r\n", "\n");
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let jobs = data.join("jobs");
    let folder = jobs.join(name);
    let failed = |e: io::Error| format!("the job {name} was not saved: {e}");
    if folder.exists() {
        if new {
            return Err(format!("there is a job {name} already"));
        }
        let user = user_of(&folder)?;
        return write_script(&folder, user, script).map_err(failed);
    }
    if names(data)?.len() >= MOST_JOBS {
        return Err(format!("a box has at most {MOST_JOBS} jobs"));
    }
    let user = next_user(&jobs)?;
    // made beside itself and renamed, so a power cut leaves no half a job;
    // a dot cannot begin a job's name
    let making = jobs.join(".making");
    let make = || {
        results::remove(&making)?;
        directory(&making, 0, user, 0o750)?;
        directory(&making.join("files"), user, user, 0o700)?;
        write_script(&making, user, script)?;
        fs::rename(&making, &folder)?;
        File::open(&jobs)?.sync_all()
    };
    make().map_err(failed)
}

fn write_script(folder: &Path, user: u32, script: &str) -> io::Result<()> {
    let beside = folder.join("run.new");
    let mut file = File::create(&beside)?;
    file.write_all(script.as_bytes())?;
    chown(&beside, Some(0), Some(user))?;
    file.set_permissions(fs::Permissions::from_mode(0o750))?;
    file.sync_all()?;
    fs::rename(&beside, folder.join("run"))?;
    File::open(folder)?.sync_all()
}

/// The names of the jobs.
pub fn names(data: &Path) -> Result<Vec<String>, String> {
    let failed = |e: io::Error| format!("the jobs cannot be listed: {e}");
    let mut names = Vec::new();
    for entry in fs::read_dir(data.join("jobs")).map_err(failed)? {
        let name = entry.map_err(failed)?.file_name().into_string().unwrap_or_default();
        if crate::state::is_a_box_name(&name) {
            names.push(name);
        }
    }
    names.sort();
    Ok(names)
}

/// The folder of a job that there is.
fn folder_of(data: &Path, name: &str) -> Result<PathBuf, String> {
    let folder = data.join("jobs").join(name);
    if folder.is_dir() {
        Ok(folder)
    } else {
        Err(format!("there is no job {name}"))
    }
}

fn plan_of(folder: &Path) -> Plan {
    match fs::read(folder.join("plan")) {
        Ok(text) => serde_json::from_slice(&text).unwrap_or_else(|e| {
            eprintln!("pipeosd: {}: its plan cannot be read: {e}", folder.display());
            Plan::default()
        }),
        Err(_) => Plan::default(),
    }
}

fn change_plan(data: &Path, name: &str, change: impl FnOnce(&mut Plan)) -> Result<(), String> {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = folder_of(data, name)?;
    let mut plan = plan_of(&folder);
    change(&mut plan);
    let text = serde_json::to_string(&plan).map_err(|e| e.to_string())?;
    write_whole(&folder, "plan", &text).map_err(|e| format!("the job {name} was not changed: {e}"))
}

/// Has a job run by itself at these times, or never.
pub fn set_schedule(data: &Path, name: &str, when: Option<&When>) -> Result<(), String> {
    if let Some(when) = when {
        when::check(when, Path::new(when::ZONES))?;
    }
    change_plan(data, name, |plan| {
        plan.when = when.cloned();
        plan.since = now();
    })
}

/// Has what a job leaves published at once, or held.
pub fn set_trusted(data: &Path, name: &str, trusted: bool, by: &str) -> Result<(), String> {
    folder_of(data, name)?;
    results::trusted(data, name, trusted, by, now())?;
    change_plan(data, name, |plan| plan.trusted = trusted)
}

/// Has what is approved of a job's results put among the office's files, or
/// no longer. It is in the plan, which is root's: a job cannot change it.
pub fn set_to_files(data: &Path, name: &str, to_files: bool, by: &str) -> Result<(), String> {
    folder_of(data, name)?;
    results::to_files(data, name, to_files, by, now())?;
    change_plan(data, name, |plan| plan.to_files = to_files)
}

/// Whether it does. Of a job that was removed, nothing does.
pub fn goes_to_files(data: &Path, name: &str) -> bool {
    folder_of(data, name).is_ok_and(|folder| plan_of(&folder).to_files)
}

/// Has the box keep a job running, or no longer, with these keys.
pub fn set_kept(data: &Path, name: &str, kept: bool, keys: &[String], by: &str) -> Result<(), String> {
    folder_of(data, name)?;
    if let Some(unknown) = keys.iter().find(|key| !door::KEYS.iter().any(|known| known.0 == *key)) {
        return Err(format!("{unknown} is not a key this box can hold"));
    }
    eprintln!("pipeosd: {by} had the job {name} kept running: {kept}, with the keys {keys:?}");
    change_plan(data, name, |plan| {
        plan.kept = kept;
        give(plan, keys);
    })
}

/// Hands a job these keys, each for the site it is for.
fn give(plan: &mut Plan, keys: &[String]) {
    plan.keys = keys.to_vec();
    let sites = keys
        .iter()
        .filter_map(|key| Some((key.clone(), egress::keyed::site_of(key)?.into())));
    plan.sites = sites.collect();
}

/// The keys a run of a job may use: those it was given, for the site each is
/// still for, that the box holds.
fn may_use<'a>(data: &Path, plan: &'a Plan) -> Vec<&'a str> {
    let still = |key: &str| {
        let given_for = plan.sites.get(key).map(String::as_str);
        given_for.is_none_or(|site| egress::keyed::site_of(key) == Some(site)) && key_file(data, key).is_file()
    };
    plan.keys.iter().map(String::as_str).filter(|key| still(key)).collect()
}

/// Whether there is such a job, and then which role's it is, if any.
pub fn role_of(data: &Path, name: &str) -> Option<Option<String>> {
    let folder = folder_of(data, name).ok()?;
    Some(plan_of(&folder).role)
}

/// The box's name as a role's job was last told it.
pub fn box_name_of(data: &Path, name: &str) -> Option<String> {
    plan_of(&folder_of(data, name).ok()?).box_name
}

/// Makes a job a role's, kept running with these keys, or no longer.
pub fn set_role(
    data: &Path,
    name: &str,
    role: Option<&str>,
    box_name: Option<&str>,
    kept: bool,
    keys: &[String],
) -> Result<(), String> {
    change_plan(data, name, |plan| {
        plan.role = role.map(Into::into);
        plan.box_name = box_name.map(Into::into);
        plan.kept = kept;
        give(plan, keys);
    })
}

/// Has a job be the trial of a script.
pub fn set_trial(data: &Path, name: &str) -> Result<(), String> {
    change_plan(data, name, |plan| plan.trial = true)
}

/// Whether there is such a job, and it is the trial of a script.
pub fn is_trial(data: &Path, name: &str) -> bool {
    folder_of(data, name).is_ok_and(|folder| plan_of(&folder).trial)
}

/// The user a job runs as.
pub fn user(data: &Path, name: &str) -> Result<u32, String> {
    user_of(&folder_of(data, name)?)
}

/// Ends a job's run, if it is running: every process of its user.
pub fn stop(data: &Path, name: &str) -> Result<(), String> {
    stop_all_of(user(data, name)?)
}

fn key_file(data: &Path, name: &str) -> PathBuf {
    data.join("vault").join(format!("key-{name}"))
}

/// The names of the keys the box holds.
pub fn keys(data: &Path) -> Vec<String> {
    let held = door::KEYS.iter().filter(|key| key_file(data, key.0).is_file());
    held.map(|key| key.0.to_string()).collect()
}

/// Keeps a key, or with none forgets it. Root's alone, in the vault.
pub fn set_key(data: &Path, name: &str, value: Option<&str>) -> Result<(), String> {
    if !door::KEYS.iter().any(|known| known.0 == name) {
        return Err(format!("{name} is not a key this box can hold"));
    }
    let file = key_file(data, name);
    let Some(value) = value.map(str::trim) else {
        return match fs::remove_file(&file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(format!("the key was not forgotten: {e}")),
            _ => Ok(()),
        };
    };
    if value.is_empty() || value.len() > 4096 || value.contains(|c: char| c.is_control()) {
        return Err("a key is one line, of at most 4096 characters".into());
    }
    let making = file.with_extension("new");
    let write = || {
        let _ = fs::remove_file(&making);
        let mut to = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&making)?;
        to.write_all(value.as_bytes())?;
        to.sync_all()?;
        fs::rename(&making, &file)
    };
    write().map_err(|e| format!("the key was not kept: {e}"))
}

/// Ends the run of every job that is kept running and is handed the key
/// `name`: a job takes its keys when it starts, so one that runs would go on
/// with the old one, for most of an hour if it is a role's. The box starts
/// it again as it does any kept job that ended. A key that was forgotten is
/// also taken from the jobs a person gave it to, so that another typed in
/// under its name goes to none of them; a role's keys are pipeOS's to say.
pub fn stop_kept_handed(data: &Path, name: &str) {
    for job in names(data).unwrap_or_default() {
        let folder = data.join("jobs").join(&job);
        let plan = plan_of(&folder);
        let running = || RUNNING.lock().unwrap_or_else(PoisonError::into_inner).contains(&folder);
        if plan.kept && plan.keys.iter().any(|key| key == name) && running() {
            eprintln!("pipeosd: the key {name} changed: the job {job} is started again with it");
            if let Err(why) = stop(data, &job) {
                eprintln!("pipeosd: {why}");
            }
        }
        if !key_file(data, name).is_file() && plan.role.is_none() && plan.keys.iter().any(|key| key == name) {
            let taken = change_plan(data, &job, |plan| {
                plan.keys.retain(|key| key != name);
                plan.sites.remove(name);
            });
            if let Err(why) = taken {
                eprintln!("pipeosd: {why}");
            }
        }
    }
}

/// What a run may reach, and how much it may send and fetch.
fn reach_of(plan: &Plan) -> door::EgressPolicy {
    let mut reach = plan.egress.clone();
    if plan.kept {
        reach.max_bytes.get_or_insert(door::KEPT_EGRESS_MAX_BYTES);
    }
    reach
}

/// Sets where a job may reach on the network.
pub fn set_egress(data: &Path, name: &str, hosts: &[String], max_bytes: Option<u64>, by: &str) -> Result<(), String> {
    let folder = folder_of(data, name)?;
    let allow_lan = plan_of(&folder).egress.allow_lan;
    if hosts.len() > MOST_HOSTS {
        return Err(format!("a job may allow at most {MOST_HOSTS} sites"));
    }
    if let Some(limit) = max_bytes
        && !(MIN_EGRESS_BYTES..=MAX_EGRESS_BYTES).contains(&limit)
    {
        return Err(format!(
            "the data limit must be between {MIN_EGRESS_BYTES} bytes and {} MB",
            MAX_EGRESS_BYTES / 1024 / 1024
        ));
    }
    let mut clean_hosts = Vec::new();
    for raw in hosts {
        let h = egress::check_host(raw, allow_lan)?;
        if !clean_hosts.contains(&h) {
            clean_hosts.push(h);
        }
    }
    if clean_hosts.iter().map(String::len).sum::<usize>() > LONGEST_SITES {
        return Err(format!(
            "the names of a job's sites may be {LONGEST_SITES} characters together"
        ));
    }
    // who let it reach what is written down first, or it is not done
    if clean_hosts != plan_of(&folder).egress.hosts {
        results::sites(data, name, &clean_hosts, by, now())?;
    }
    change_plan(data, name, |plan| {
        plan.egress.hosts = clean_hosts;
        plan.egress.max_bytes = max_bytes;
    })
}

/// Allows or blocks a job from reaching RFC1918 local-network addresses.
pub fn set_allow_lan(data: &Path, name: &str, allow_lan: bool, by: &str) -> Result<(), String> {
    let folder = folder_of(data, name)?;
    if !allow_lan
        && plan_of(&folder)
            .egress
            .hosts
            .iter()
            .any(|h| egress::host_requires_lan(h))
    {
        return Err("take local-network sites off this job's allowed sites first".into());
    }
    results::lan(data, name, allow_lan, by, now())?;
    change_plan(data, name, |plan| plan.egress.allow_lan = allow_lan)
}

/// Allows or blocks a job from falling back to TLS 1.2 for older sites.
pub fn set_allow_tls12(data: &Path, name: &str, allow_tls12: bool, by: &str) -> Result<(), String> {
    folder_of(data, name)?;
    results::tls12(data, name, allow_tls12, by, now())?;
    change_plan(data, name, |plan| plan.egress.allow_tls12 = allow_tls12)
}

/// Takes a job away, with its files, its history and what waits. What it
/// published stays.
pub fn remove(data: &Path, name: &str, working: &Working) -> Result<(), String> {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let folder = folder_of(data, name)?;
    let Some(_not_meanwhile) = Running::begin(&folder) else {
        return Err(format!("the job {name} is running; remove it when it has ended"));
    };
    // what its calls of the assistant used goes on being counted
    if let Err(why) = usage::take_in_job(data, name, working) {
        eprintln!("pipeosd: {why}");
    }
    let making = data.join("jobs/.making");
    let remove = || {
        results::remove(&making)?;
        fs::rename(&folder, &making)?;
        File::open(data.join("jobs"))?.sync_all()?;
        results::remove(&making)?;
        results::remove(&results::folder(data).join("held").join(name))?;
        results::remove(&results::folder(data).join("tried").join(name))?;
        results::remove(&results::folder(data).join("meta").join(name))
    };
    remove().map_err(|e| format!("the job {name} was not removed: {e}"))?;
    FULL.lock().unwrap_or_else(PoisonError::into_inner).remove(&folder);
    working.forget_history(name);
    Ok(())
}

/// What a job runs.
pub fn script(data: &Path, name: &str) -> Result<String, String> {
    let file = folder_of(data, name)?.join("run");
    fs::read_to_string(file).map_err(|e| format!("what the job {name} runs cannot be read: {e}"))
}

/// How much of what a job printed its page shows.
const PRINTED_SHOWN: u64 = 2 * 1024;

/// The end of what a job's last run printed, or the one going on: whole
/// lines, and nothing that is not text. Nothing, when it cannot be read.
pub fn printed(data: &Path, name: &str) -> String {
    printed_end(data, name, PRINTED_SHOWN)
}

/// As [`printed`], with as much of the end as is asked for.
pub fn printed_end(data: &Path, name: &str, most: u64) -> String {
    let read = || -> Result<Vec<u8>, String> {
        let mut file = File::open(folder_of(data, name)?.join("output")).map_err(|e| e.to_string())?;
        let length = file.metadata().map_or(0, |found| found.len());
        let from = length.saturating_sub(most);
        let mut end = Vec::new();
        file.seek(SeekFrom::Start(from))
            .and_then(|_| file.take(most).read_to_end(&mut end))
            .map_err(|e| e.to_string())?;
        // not half a line, when the beginning was left out
        if from > 0 {
            let first = end
                .iter()
                .position(|byte| *byte == b'\n')
                .map_or(end.len(), |at| at + 1);
            end.drain(..first);
        }
        Ok(end)
    };
    let text = String::from_utf8_lossy(&read().unwrap_or_default()).into_owned();
    let text = text.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    egress::keyed::without_words(&data.join("jobs").join(name), text)
}

/// Every job, and how it is getting on.
pub fn list(data: &Path, working: &Working) -> Result<Vec<Job>, String> {
    let held = keys(data);
    let jobs = names(data)?.into_iter().filter_map(|name| {
        let folder = data.join("jobs").join(&name);
        let plan = plan_of(&folder);
        if is_a_helper(&plan) {
            return None;
        }
        let zone = plan
            .when
            .as_ref()
            .and_then(|when| when::Zone::named(&when.zone, Path::new(when::ZONES)).ok());
        let next = match (&plan.when, &zone) {
            (Some(when), Some(zone)) => when::around(when, zone, now()).1.map(|next| zone.says(next)),
            _ => None,
        };
        let (runs, started) = runs_of(&folder, working, &name);
        let refusals = |at| if at == 0 { LAST_REFUSALS_SHOWN } else { REFUSALS_SHOWN };
        let runs = runs.iter().enumerate();
        let runs = runs
            .filter_map(|(at, line)| run_of(line, zone.as_ref(), refusals(at)))
            .collect();
        let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).contains(&folder);
        let current = started.map(|started| current_run(started, zone.as_ref(), now()));
        let waits = waits_for(&plan.keys, plan.role.as_deref(), &held);
        Some(Job {
            name,
            when: plan.when,
            next,
            trusted: plan.trusted,
            to_files: plan.to_files,
            running,
            runs,
            current,
            egress: plan.egress,
            kept: plan.kept,
            keys: plan.keys,
            waits,
        })
    });
    Ok(jobs.collect())
}

/// The keys a job waits for: those it is handed and the box does not hold,
/// as a person says them. Nothing is remembered of it, so however often the
/// job runs there is one thing to tell, until the key is typed in.
fn waits_for(handed: &[String], role: Option<&str>, held: &[String]) -> Vec<String> {
    let has = |keys: &[String], name: &str| keys.iter().any(|key| key == name);
    // Claude is paid for in one of two ways, and either key will do
    const CLAUDE: [&str; 2] = ["ANTHROPIC_API_KEY", "CLAUDE_CODE_OAUTH_TOKEN"];
    let claude_held = CLAUDE.iter().any(|name| has(handed, name) && has(held, name));
    let (mut claude, mut others) = (Vec::new(), Vec::new());
    for (name, called) in door::KEYS {
        if !has(handed, name) || has(held, name) {
            continue;
        }
        let said = format!("the {called} key");
        if CLAUDE.contains(&name) {
            if !claude_held {
                claude.push(said);
            }
        // the box's own assistant is handed GitHub's key if there is one,
        // and does its work without
        } else if !(role == Some(crate::resident::JOB) && name == "GH_TOKEN") {
            others.push(said);
        }
    }
    if !claude.is_empty() {
        others.insert(0, claude.join(" or "));
    }
    others
}

/// One line of a job's history, as it is kept. The fields are in the order
/// of the alphabet, as the lines have had them from the first.
#[derive(serde::Serialize, serde::Deserialize)]
struct Kept {
    /// What the script ended with; none when it was stopped.
    code: Option<i32>,
    /// What it did on the network; left out of the line when nothing.
    #[serde(default, skip_serializing_if = "EgressSummary::is_empty")]
    network: EgressSummary,
    problem: Option<String>,
    seconds: u64,
    /// In seconds since 1970.
    started: u64,
}

/// One line of a history.
fn run_of(line: &str, zone: Option<&when::Zone>, refusals: usize) -> Option<JobRun> {
    let line: Kept = serde_json::from_str(line).ok()?;
    Some(JobRun {
        at: at(line.started, zone),
        seconds: line.seconds,
        problem: in_plain_words(line.problem.as_deref(), line.code).map(Into::into),
        network: shown(line.network, refusals),
    })
}

/// One run that ended, as the list of notices reads it.
pub struct Ended {
    pub started: u64,
    pub seconds: u64,
    /// Why it did not work, in plain words, if it did not.
    pub problem: Option<String>,
}

/// Every run of a job that its history still has, the oldest first.
pub fn history(working: &Working, name: &str) -> Vec<Ended> {
    let lines = working.last_of_history(name, usize::MAX);
    let kept = lines
        .iter()
        .rev()
        .filter_map(|line| serde_json::from_str::<Kept>(line).ok());
    kept.map(|line| Ended {
        started: line.started,
        seconds: line.seconds,
        problem: in_plain_words(line.problem.as_deref(), line.code).map(Into::into),
    })
    .collect()
}

/// What the last run of a job asked for on the network and was refused.
pub fn last_refused(working: &Working, name: &str) -> Vec<String> {
    let last = working.last_of_history(name, 1);
    let last = last.first().and_then(|line| serde_json::from_str::<Kept>(line).ok());
    last.map_or_else(Vec::new, |line| line.network.blocked)
}

/// Text without the value of any key the box holds: what a script printed or
/// a file holds may have one in it.
pub fn without_keys(data: &Path, text: &str) -> String {
    let mut text = text.to_string();
    for key in keys(data) {
        if let Ok(value) = fs::read_to_string(key_file(data, &key))
            && !value.is_empty()
        {
            text = text.replace(&value, "[a key]");
        }
    }
    text
}

/// The run going on, which is not in the history until it ends: it began at
/// `started`, as [`STARTED`] has it.
fn current_run(started: u64, zone: Option<&when::Zone>, now: u64) -> JobRun {
    JobRun {
        at: at(started, zone),
        seconds: now.saturating_sub(started),
        problem: None,
        network: EgressSummary::default(),
    }
}

/// The last lines of a job's history, and when the run going on began, if
/// there is one. Both are of one moment: see [`Running::ended`].
fn runs_of(folder: &Path, working: &Working, name: &str) -> (Vec<String>, Option<u64>) {
    let started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    (working.last_of_history(name, RUNS_SHOWN), started.get(folder).copied())
}

/// A moment as clocks where the job's schedule is say it, or else in UTC.
fn at(moment: u64, zone: Option<&when::Zone>) -> String {
    match zone {
        Some(zone) => zone.says(moment),
        None => {
            let (day, hour, minute) = (
                release::list::Day::from_clock(moment),
                moment / 3600 % 24,
                moment / 60 % 60,
            );
            format!("{day} {hour:02}:{minute:02} UTC")
        }
    }
}

/// Why a run did not work, for somebody in an office: no numbers a script
/// ended with, and nothing the system said. What was written down stays in
/// the history as it was.
fn in_plain_words(problem: Option<&str>, code: Option<i32>) -> Option<Cow<'static, str>> {
    let Some(why) = problem else {
        return match code {
            Some(0) => None,
            Some(_) => Some("the script reported that it failed".into()),
            None => Some("it was stopped before it finished".into()),
        };
    };
    // what `room_left` says
    if let Some((_, size)) = why.split_once(" keeps more than ") {
        return Some(
            format!("it keeps more than {size} on the box, the most it may, so the box stopped it and deleted nothing")
                .into(),
        );
    }
    // what `run` and `results::gather` say
    let of_results = why.starts_with("what it left ");
    let said = if why.contains(" was stopped after ") {
        "it took too long, so the box stopped it"
    } else if why.starts_with("it left a file with a name") {
        "it left a file with a name this box does not take"
    } else if why.starts_with("it left something") {
        "it left something that is not an ordinary file"
    } else if why.starts_with("it left more than") || of_results && why.contains(": more than ") {
        "it left more files, or larger ones, than the box takes"
    } else if of_results && why.ends_with(" wait already") {
        "too many of its results are waiting for approval"
    } else if of_results {
        "the box could not keep what it left"
    } else if why.starts_with("what it keeps cannot be measured") {
        "the box could not measure what it keeps"
    } else {
        "something went wrong on the box"
    };
    Some(said.into())
}

/// What a run did on the network, short enough for the list of jobs:
/// nothing sent is left out of the sums, but most sites lose their names.
fn shown(mut network: EgressSummary, refusals: usize) -> EgressSummary {
    let cut = |name: &str| name.chars().take(NAME_SHOWN).collect::<String>();
    network.allowed.sort_by_key(|site| std::cmp::Reverse(site.bytes_sent));
    let rest = network.allowed.split_off(SITES_SHOWN.min(network.allowed.len()));
    for site in &mut network.allowed {
        site.host = cut(&site.host);
    }
    if !rest.is_empty() {
        let sum = |of: fn(&door::HostTraffic) -> u64| rest.iter().map(of).fold(0, u64::saturating_add);
        network.allowed.push(door::HostTraffic {
            host: format!("{} {}", rest.len(), door::OTHER_SITES),
            requests: rest.iter().map(|site| site.requests).fold(0, u32::saturating_add),
            bytes_sent: sum(|site| site.bytes_sent),
            bytes_received: sum(|site| site.bytes_received),
        });
    }
    let more = network.blocked.len().saturating_sub(refusals);
    network.blocked.truncate(refusals);
    for refused in &mut network.blocked {
        *refused = cut(refused);
    }
    if more > 0 {
        network.blocked.push(format!("and {more} more"));
    }
    network
}

/// Stops what jobs left running when this program last ended, if it ended
/// with a job running: nothing of a job's outlives its run, and one that
/// did could take a port jobs' sites are asked at before this program holds
/// it again. Only root can; anybody else has no jobs to run either.
pub fn stop_leftovers() {
    let users = || -> io::Result<BTreeSet<u32>> {
        let mut users = BTreeSet::new();
        for entry in fs::read_dir("/proc")? {
            let Ok(status) = fs::read_to_string(entry?.path().join("status")) else {
                continue;
            };
            let user = status
                .lines()
                .find_map(|line| line.strip_prefix("Uid:"))
                .and_then(|rest| rest.split_whitespace().next()?.parse::<u32>().ok());
            users.extend(user.filter(|user| (FIRST_USER..=LAST_USER).contains(user)));
        }
        Ok(users)
    };
    if fs::metadata("/proc/self").map_or(true, |me| me.uid() != 0) {
        return;
    }
    for user in users().unwrap_or_default() {
        if let Err(why) = stop_all_of(user) {
            eprintln!("pipeosd: {why}");
        }
    }
}

/// The jobs whose time has come, and those that say they last started
/// after now: the clock was ahead then, or is behind now. One that was
/// missed, because the box was off, is run when it is on again, once.
pub fn due(data: &Path, now: u64) -> Result<(Vec<String>, Vec<String>), String> {
    let (mut due, mut ahead) = (Vec::new(), Vec::new());
    for name in names(data)? {
        let folder = data.join("jobs").join(&name);
        let plan = plan_of(&folder);
        if plan.kept {
            let running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner).contains(&folder);
            let full = FULL.lock().unwrap_or_else(PoisonError::into_inner);
            let full = full.get(&folder).is_some_and(|since| since.elapsed() < FULL_PAUSE);
            if !running && !full && last_started(&folder).is_none_or(|started| started + KEPT_PAUSE <= now) {
                due.push(name);
            }
            continue;
        }
        let Some(when) = plan.when else { continue };
        let Ok(zone) = when::Zone::named(&when.zone, Path::new(when::ZONES)) else {
            continue;
        };
        let started = last_started(&folder);
        if started.is_some_and(|started| started > now) || plan.since > now {
            ahead.push(name);
        } else if is_time(when::around(&when, &zone, now).0, plan.since, started) {
            due.push(name);
        }
    }
    Ok((due, ahead))
}

fn last_started(folder: &Path) -> Option<u64> {
    let text = fs::read_to_string(folder.join("last-started")).ok()?;
    text.trim().parse().ok()
}

/// Has a job's schedule begin now: nothing before now is caught up with.
/// For one whose times are after now, once the clock is known to be right.
pub fn begin_now(data: &Path, name: &str) -> Result<(), String> {
    let folder = folder_of(data, name)?;
    let now = now();
    if last_started(&folder).is_some_and(|started| started > now) {
        write_whole(&folder, "last-started", &now.to_string()).map_err(|e| e.to_string())?;
    }
    change_plan(data, name, |plan| plan.since = plan.since.min(now))
}

/// Has every job's schedule begin now, for a box that was brought back
/// from a backup: a time that passed since the backup was made may have
/// been run by the box that died, and is not run again.
pub fn all_from_now(data: &Path) -> Result<(), String> {
    let now = now();
    for name in names(data)? {
        change_plan(data, &name, |plan| plan.since = now)?;
    }
    Ok(())
}

/// Whether the last time it should have started, it did not.
fn is_time(should: Option<u64>, since: u64, started: Option<u64>) -> bool {
    should.is_some_and(|should| should >= since && started.is_none_or(|started| started < should))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// Writes a small file of root's whole, or leaves the one that was there.
fn write_whole(folder: &Path, name: &str, text: &str) -> io::Result<()> {
    let beside = folder.join(format!("{name}.new"));
    let mut file = File::create(&beside)?;
    writeln!(file, "{text}")?;
    file.set_permissions(fs::Permissions::from_mode(0o600))?;
    file.sync_all()?;
    fs::rename(&beside, folder.join(name))?;
    File::open(folder)?.sync_all()
}

/// The user a job runs as. A number outside the range is refused: a folder
/// that had become root's must not make its job root.
fn user_of(folder: &Path) -> Result<u32, String> {
    let user = fs::symlink_metadata(folder.join("files"))
        .map_err(|e| format!("the job's files cannot be found: {e}"))?
        .uid();
    if (FIRST_USER..=LAST_USER).contains(&user) {
        Ok(user)
    } else {
        Err(format!("the job's files belong to user {user}, who is not a job"))
    }
}

/// One more than the highest in use.
fn next_user(jobs: &Path) -> Result<u32, String> {
    let mut next = FIRST_USER;
    for entry in fs::read_dir(jobs).map_err(|e| format!("the jobs cannot be listed: {e}"))? {
        let folder = entry.map_err(|e| format!("the jobs cannot be listed: {e}"))?.path();
        if !folder.ends_with(".making") {
            next = next.max(user_of(&folder).map_err(|e| format!("{}: {e}", folder.display()))? + 1);
        }
    }
    if next > LAST_USER {
        return Err("every user number for jobs is taken".into());
    }
    Ok(next)
}

/// How a run ended.
pub struct Ran {
    /// The number it ended with; `None` if it was stopped.
    pub code: Option<i32>,
    /// The end of what it printed.
    pub output: String,
}

/// The jobs running now. A job is not run twice at once: its user is how
/// what it leaves behind is found.
static RUNNING: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// A job that is running now and that a restart would cut off, if there is
/// one. A job that is kept running is not one: it is started again when the
/// box is, and a box with such a job could otherwise never be updated.
pub fn running() -> Option<String> {
    held_by(&RUNNING.lock().unwrap_or_else(PoisonError::into_inner))
}

fn held_by(running: &BTreeSet<PathBuf>) -> Option<String> {
    let name = running.iter().find(|folder| !plan_of(folder).kept)?.file_name()?;
    Some(name.to_string_lossy().into_owned())
}

struct Running(PathBuf);

impl Running {
    fn begin(folder: &Path) -> Option<Self> {
        let mut running = RUNNING.lock().unwrap_or_else(PoisonError::into_inner);
        running.insert(folder.into()).then(|| Running(folder.into()))
    }

    /// Puts the run in the job's history and, in the same step, stops showing
    /// it as going on: a page never lists it twice, nor misses it.
    fn ended(&self, working: &Working, name: &str, line: &str) -> Result<(), String> {
        let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
        started.remove(&self.0);
        working.add_to_history(name, line)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        STARTED.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
        RUNNING.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.0);
    }
}

/// When each run that is going on began. Kept here and not read from the
/// stick, where the start of a run and of the one before it can be the same
/// second: a job run again at once was then shown as not running.
static STARTED: Mutex<BTreeMap<PathBuf, u64>> = Mutex::new(BTreeMap::new());

/// Writes down that a job starts now, straight to the stick: after a power
/// cut the box must not think it has yet to run, and run it twice (#520).
fn write_started(folder: &Path) -> io::Result<u64> {
    let now = now();
    write_whole(folder, "last-started", &now.to_string())?;
    STARTED
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(folder.to_path_buf(), now);
    Ok(now)
}

/// The most a job keeps: what its plan says, or else what its kind does. The
/// coordinator of a team builds nothing, and has no more than any job.
fn room_of(plan: &Plan) -> u64 {
    // neither of these builds anything
    let small = [cluster::Role::Coordinator.name(), crate::drafts::ROLE];
    plan.room.unwrap_or(match plan.role.as_deref() {
        Some(role) if !small.contains(&role) => ROLE_ROOM,
        _ => ROOM,
    })
}

/// A size in whole gigabytes, or whole megabytes if it is not one.
fn size(bytes: u64) -> String {
    const MB: u64 = 1024 * 1024;
    if bytes >= 1024 * MB {
        format!("{} GB", bytes / (1024 * MB))
    } else {
        format!("{} MB", bytes / MB)
    }
}

/// What a job keeps on the data volume, as the room it takes there: its
/// folder, and what it left that waits or is published. No link is followed,
/// and a file with two names is counted once.
fn keeps(data: &Path, name: &str) -> io::Result<u64> {
    // gone, or no longer a folder, since it was listed: the job is at work
    let gone = |e: &io::Error| matches!(e.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory);
    let results = results::folder(data);
    let mut to_see = vec![data.join("jobs").join(name)];
    to_see.extend(["held", "published", "meta", "tried"].map(|side| results.join(side).join(name)));
    let (mut bytes, mut linked) = (0u64, HashSet::new());
    while let Some(folder) = to_see.pop() {
        let entries = match fs::read_dir(&folder) {
            Err(e) if gone(&e) => continue,
            entries => entries?,
        };
        for entry in entries {
            let entry = entry?;
            let found = match entry.metadata() {
                Err(e) if gone(&e) => continue,
                found => found?,
            };
            if found.is_dir() {
                to_see.push(entry.path());
            } else if found.nlink() > 1 && !linked.insert((found.dev(), found.ino())) {
                continue;
            }
            bytes = bytes.saturating_add(found.blocks().saturating_mul(512));
        }
    }
    Ok(bytes)
}

/// Whether a job keeps no more than it may, or why it is not to go on. What
/// cannot be measured is not taken to be little.
fn room_left(data: &Path, name: &str, room: u64) -> Result<(), String> {
    match keeps(data, name) {
        Ok(bytes) if bytes <= room => Ok(()),
        Ok(_) => Err(format!("the job {name} keeps more than {}", size(room))),
        Err(e) => Err(format!("what it keeps cannot be measured: {e}")),
    }
}

/// The jobs that were last found to keep too much, and when.
static FULL: Mutex<BTreeMap<PathBuf, Instant>> = Mutex::new(BTreeMap::new());

fn found_full(folder: &Path, full: bool) {
    let mut found = FULL.lock().unwrap_or_else(PoisonError::into_inner);
    if full {
        found.insert(folder.into(), Instant::now());
    } else {
        found.remove(folder);
    }
}

/// Runs a job as its own user, and waits for it. Whatever it started and
/// left running is stopped with it.
pub fn run(
    data: &Path,
    name: &str,
    limit: Duration,
    working: &Working,
    egress_test: &egress::TestOptions,
) -> Result<Ran, String> {
    let folder = data.join("jobs").join(name);
    if !folder.is_dir() {
        return Err(format!("there is no job {name}"));
    }
    let Some(running) = Running::begin(&folder) else {
        return Err(format!("the job {name} is already running"));
    };
    // only now: until here the job could be removed, and another made
    let user = user_of(&folder)?;
    let plan = plan_of(&folder);
    let limit = if plan.kept { door::KEPT_LIMIT } else { limit };
    // before anything of the last run is emptied: a job that keeps too much
    // is not started, and all it wrote stays as it is
    let room = room_of(&plan);
    let has_room = room_left(data, name, room);
    found_full(&folder, has_room.is_err());
    if let Err(why) = has_room {
        let started = write_started(&folder).map_err(|e| format!("the job {name} was not started: {e}"))?;
        let line = Kept {
            code: None,
            network: EgressSummary::default(),
            problem: Some(why.clone()),
            seconds: 0,
            started,
        };
        let line = serde_json::to_string(&line).unwrap_or_default();
        if let Err(why) = running.ended(working, name, &line) {
            eprintln!("pipeosd: {why}");
        }
        return Err(why);
    }
    let mut output = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(folder.join("output"))
        .map_err(|e| format!("what the job prints cannot be kept: {e}"))?;
    let printed = |file: &File| file.try_clone().map_err(|e| e.to_string());
    let files = folder.join("files");
    let leaves = folder.join("results");
    results::remove(&leaves)
        .and_then(|()| directory(&leaves, user, user, 0o700))
        .map_err(|e| format!("the job {name} has nowhere to leave results: {e}"))?;
    // its keys, which it never holds: it has a word for each, which the box
    // trades for the key on the way to the one site that key is for
    let mut keys = egress::keyed::Keys::new(data.join("vault"), &may_use(data, &plan))?;
    // private messages come over pipe's daemon, which the resident keeps
    if plan.role.as_deref() == Some(crate::resident::JOB) {
        keys.pass_the_relay();
    }
    let gh = folder.join("gh");
    keys.open_socket(&gh, user)
        .map_err(|e| format!("the job {name} has no way to GitHub: {e}"))?;
    keys.remember(&folder);
    // also for a job with no site allowed: what it asks for is refused, and
    // written down, which is how an Owner is asked about it (#386)
    let proxy = egress::RunningProxy::start(
        egress::a_port()?,
        reach_of(&plan),
        Instant::now() + limit,
        egress_test.clone(),
        Some(keys),
    )?;
    let started_at = write_started(&folder).map_err(|e| format!("the job {name} was not started: {e}"))?;
    // Another user with no groups of root's, which the standard library
    // sees to, and no way back: setpriv makes a set-uid program powerless.
    let tools = crate::tools::bin(data);
    let largest = if tools.is_some() {
        LARGEST_BUILT_FILE
    } else {
        LARGEST_FILE
    };
    let mut command = Command::new("prlimit");
    command
        // what it prints is a file too, and root's
        .arg(format!("--fsize={largest}"))
        // so many that no script notices, and too few to fill the table of
        // processes, with which nothing else could be started
        .arg(format!("--nproc={MOST_PROCESSES}"))
        .args(["setpriv", "--no-new-privs"])
        .arg(folder.join("run"))
        .env_clear()
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("HOME", &files)
        .env("RESULTS", &leaves)
        .env("OFFICE", data.join("files"))
        .current_dir(&files)
        .stdin(Stdio::null())
        .stdout(printed(&output)?)
        .stderr(printed(&output)?)
        .uid(user)
        .gid(user);
    for (k, v) in proxy.env_vars() {
        command.env(k, v);
    }
    // a role's job is told which, and where what people asked for is
    if let Some(role) = &plan.role {
        command.env("ROLE", role).env("ASKED", folder.join("asked"));
        command.env("BOX", plan.box_name.as_deref().unwrap_or("pipeos"));
    }
    // The assistant and the board, when an Owner has turned them on: a job
    // finds each by its name, `claude` and `pipe`.
    // And the build tools: `cc`, `make`, `cargo`.
    let on = door::Program::ALL.map(|program| crate::fetched::version(data, program).is_some());
    let mut path = String::from("/usr/local/bin:/usr/bin:/bin");
    // a script is tried without the assistant
    let given = |(program, on): &(door::Program, bool)| *on && !(plan.trial && *program == door::Program::Claude);
    for (program, _) in door::Program::ALL.into_iter().zip(on).filter(given) {
        path += &format!(":{}", crate::fetched::folder(data, program).display());
    }
    if let Some(tools) = tools {
        path += &format!(":{}", tools.display());
    }
    command.env("PATH", path);
    // The assistant is told to speak to Anthropic's own site and no other,
    // so that the one site an Owner is asked about is that one, and to use
    // the system's search program, as its own is not for Alpine.
    if on[0] {
        command
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env("DISABLE_AUTOUPDATER", "1")
            .env("USE_BUILTIN_RIPGREP", "0");
    }
    let started = command.spawn();
    let mut child = match started {
        Ok(child) => child,
        Err(e) => return Err(format!("the job {name} did not start: {e}")),
    };
    let began = Instant::now();
    let mut measure_at = began + MEASURE_EVERY;
    let mut ended = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if began.elapsed() < limit => {
                let now = Instant::now();
                if now >= measure_at {
                    if let Err(why) = room_left(data, name, room) {
                        break Err(why);
                    }
                    measure_at = Instant::now() + MEASURE_EVERY.max(now.elapsed() * MEASURE_SHARE);
                }
                thread::sleep(Duration::from_millis(50));
            }
            Ok(None) => break Err(format!("the job {name} was stopped after {} seconds", limit.as_secs())),
            Err(e) => break Err(format!("the job {name} could not be waited for: {e}")),
        }
    };
    let swept = stop_all_of(user);
    let egress_summary = proxy.finish();
    if let Err(why) = results::remove(&gh) {
        eprintln!("pipeosd: {}: {why}", gh.display());
    }
    // once more, now that it writes nothing: one that was quick, or wrote
    // much at the end, has failed too
    let has_room = room_left(data, name, room);
    found_full(&folder, has_room.is_err());
    if let Err(why) = has_room {
        ended = ended.and(Err(why));
    }
    let code = ended.as_ref().ok().and_then(ExitStatus::code);
    // only once nothing of the job's is left running to change it
    let gathered = match (&swept, code) {
        (Ok(()), Some(0)) => {
            // as it is now: an Owner may have stopped trusting it meanwhile
            let Plan { trusted, to_files, .. } = plan_of(&folder);
            let goes = if plan.trial {
                results::Goes::Tried
            } else if trusted {
                results::Goes::Published { to_files }
            } else {
                results::Goes::Held
            };
            results::gather(data, name, started_at, &leaves, user, goes)
        }
        _ => Ok(0),
    };
    // beside what it left, for whoever reviews that; and in the job's
    // history below, where a run that left nothing is seen too
    let meta_saved = if matches!(gathered, Ok(count) if count > 0) {
        results::save_egress_meta(data, name, started_at, &egress_summary)
    } else {
        Ok(())
    };
    let gathered = gathered.map(drop).and(meta_saved);
    let problem = ended
        .as_ref()
        .err()
        .or(swept.as_ref().err())
        .or(gathered.as_ref().err());
    let line = Kept {
        code,
        network: egress_summary,
        problem: problem.cloned(),
        seconds: began.elapsed().as_secs(),
        started: started_at,
    };
    let line = serde_json::to_string(&line).unwrap_or_default();
    if let Err(why) = running.ended(working, name, &line) {
        eprintln!("pipeosd: {why}");
    }
    if ended.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    swept?;
    let status = ended?;
    gathered?;
    let length = output.metadata().map_or(0, |found| found.len());
    let mut end = Vec::new();
    output
        .seek(SeekFrom::Start(length.saturating_sub(OUTPUT_SHOWN)))
        .and_then(|_| output.take(OUTPUT_SHOWN).read_to_end(&mut end))
        .map_err(|e| format!("what the job printed cannot be read: {e}"))?;
    let mut output = egress::keyed::without_words(&folder, String::from_utf8_lossy(&end).into_owned());
    if let Some(signal) = status.signal() {
        output.push_str(&format!("\nstopped by signal {signal}"));
    }
    Ok(Ran {
        code: status.code(),
        output,
    })
}

/// Stops every process of a job's user, until there are none: one may start
/// another while it is being stopped.
fn stop_all_of(user: u32) -> Result<(), String> {
    for _ in 0..100 {
        // all of them in one step, by one of their own: looking for them
        // one after another could miss one that was just started
        let helper = Command::new("kill")
            .args(["-KILL", "-1"])
            .uid(user)
            .gid(user)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        // the job can stop its own, this one too: it is not waited for long
        if let Ok(mut helper) = helper {
            let began = Instant::now();
            while matches!(helper.try_wait(), Ok(None)) && began.elapsed() < Duration::from_secs(2) {
                thread::sleep(Duration::from_millis(5));
            }
            let _ = helper.kill();
            let _ = helper.wait();
        }
        let left = processes_of(user).map_err(|e| format!("what is running cannot be listed: {e}"))?;
        if left.is_empty() {
            return Ok(());
        }
        // one that ended meanwhile makes kill fail, which is no matter
        let _ = Command::new("kill")
            .arg("-KILL")
            .args(&left)
            .stderr(Stdio::null())
            .status();
        thread::sleep(Duration::from_millis(20));
    }
    Err(format!("what the job started could not all be stopped (user {user})"))
}

/// The live processes of a user, from what the kernel says of each. The
/// owner of the files in `/proc` is not used: a process can change it.
fn processes_of(user: u32) -> io::Result<Vec<String>> {
    let mut found = Vec::new();
    for entry in fs::read_dir("/proc")? {
        let entry = entry?;
        let Ok(number) = entry.file_name().into_string() else {
            continue;
        };
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            continue;
        }
        // gone since it was listed
        let Ok(status) = fs::read_to_string(entry.path().join("status")) else {
            continue;
        };
        if is_live_and_of(&status, user) {
            found.push(number);
        }
    }
    Ok(found)
}

fn is_live_and_of(status: &str, user: u32) -> bool {
    let field = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next())
    };
    field("Uid:") == Some(user.to_string().as_str()) && field("State:") != Some("Z")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_job_kept_running_may_move_more_in_its_longer_run_unless_an_owner_set_a_limit() {
        let moves = |kept, max_bytes| {
            let egress = door::EgressPolicy {
                max_bytes,
                ..Default::default()
            };
            let plan = Plan {
                kept,
                egress,
                ..Default::default()
            };
            reach_of(&plan).max_bytes
        };
        assert_eq!(moves(false, None), None);
        assert_eq!(moves(true, None), Some(door::KEPT_EGRESS_MAX_BYTES));
        assert_eq!(moves(true, Some(2048)), Some(2048));
    }

    #[test]
    fn a_job_waits_for_the_keys_it_is_handed_and_the_box_has_not() {
        let names = |names: &[&str]| names.iter().map(|name| (*name).to_string()).collect::<Vec<_>>();
        let all = names(&door::KEYS.map(|key| key.0));
        assert_eq!(waits_for(&[], None, &[]), names(&[]));
        assert_eq!(waits_for(&names(&["GH_TOKEN"]), None, &[]), names(&["the GitHub key"]));
        assert_eq!(waits_for(&all, None, &all), names(&[]));
        assert_eq!(
            waits_for(&all, None, &[]),
            names(&[
                "the Claude key or the Claude subscription key",
                "the GitHub key",
                "the pipe key"
            ])
        );
        // either of Claude's two does, if the job is handed the one there is
        let subscription = names(&["CLAUDE_CODE_OAUTH_TOKEN", "GH_TOKEN", "PIPE_RELAY_TOKEN"]);
        assert_eq!(waits_for(&all, None, &subscription), names(&[]));
        assert_eq!(
            waits_for(&names(&["ANTHROPIC_API_KEY"]), None, &subscription),
            names(&["the Claude key"])
        );
        // the box's own assistant works without GitHub's, and only it
        let held = names(&["ANTHROPIC_API_KEY", "PIPE_RELAY_TOKEN"]);
        assert_eq!(waits_for(&all, Some(crate::resident::JOB), &held), names(&[]));
        assert_eq!(waits_for(&all, Some("builder"), &held), names(&["the GitHub key"]));
    }

    #[test]
    fn a_job_that_was_handed_a_key_before_keeps_it_for_the_site_it_was_for() {
        let data = std::env::temp_dir().join(format!("pipeosd-grants-{}", std::process::id()));
        for folder in ["vault", "jobs/old", "jobs/team"] {
            fs::create_dir_all(data.join(folder)).unwrap();
        }
        // as a plan was written until now: names, and nothing of a site
        let before = r#"{"kept":true,"keys":["GH_TOKEN","PIPE_RELAY_TOKEN"]}"#;
        let role = r#"{"kept":true,"keys":["GH_TOKEN"],"role":"builder"}"#;
        fs::write(data.join("jobs/old/plan"), before).unwrap();
        fs::write(data.join("jobs/team/plan"), role).unwrap();
        set_key(&data, "GH_TOKEN", Some("stand-in")).unwrap();
        let plan = plan_of(&data.join("jobs/old"));
        assert_eq!(may_use(&data, &plan), ["GH_TOKEN"]);
        // given for another site than the name is for now: it goes to nobody
        let mut moved = plan_of(&data.join("jobs/old"));
        moved.sites.insert("GH_TOKEN".into(), "elsewhere.example".into());
        assert!(may_use(&data, &moved).is_empty());
        // forgotten, it is taken from the job a person gave it to, so that the
        // next under its name is not that job's; a role goes on having it
        set_key(&data, "GH_TOKEN", None).unwrap();
        stop_kept_handed(&data, "GH_TOKEN");
        set_key(&data, "GH_TOKEN", Some("another")).unwrap();
        assert!(may_use(&data, &plan_of(&data.join("jobs/old"))).is_empty());
        assert_eq!(plan_of(&data.join("jobs/old")).keys, ["PIPE_RELAY_TOKEN"]);
        assert_eq!(may_use(&data, &plan_of(&data.join("jobs/team"))), ["GH_TOKEN"]);
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_process_is_told_by_its_user_and_not_counted_once_dead() {
        let status = |state: &str, uid: u32| format!("Name:\tx\nState:\t{state} (x)\nUid:\t{uid}\t0\t0\t0\n");
        assert!(is_live_and_of(&status("S", 10_001), 10_001));
        assert!(!is_live_and_of(&status("S", 1_000), 10_001));
        assert!(!is_live_and_of(&status("Z", 10_001), 10_001));
    }

    #[test]
    fn the_sites_and_the_network_use_of_every_job_fit_in_one_answer() {
        let site = |n: usize| door::HostTraffic {
            host: format!("{n}{}", "x".repeat(250)),
            requests: u32::MAX,
            bytes_sent: u64::MAX - n as u64,
            bytes_received: u64::MAX,
        };
        let most = EgressSummary {
            allowed: (0..20).map(site).collect(),
            blocked: (0..20).map(|n| format!("{n}{}", "\"".repeat(100))).collect(),
        };
        let last = serde_json::to_string(&shown(most.clone(), LAST_REFUSALS_SHOWN))
            .unwrap()
            .len();
        let network = shown(most, REFUSALS_SHOWN);
        assert_eq!(network.allowed.len(), SITES_SHOWN + 1);
        assert_eq!(network.allowed[SITES_SHOWN].host, "19 other sites");
        assert_eq!(network.blocked.last().unwrap(), "and 19 more");
        let run = serde_json::to_string(&network).unwrap().len();
        let all = MOST_JOBS * ((RUNS_SHOWN - 1) * run + last + LONGEST_SITES + MOST_HOSTS * 3);
        // with room for what an answer could hold before, which was all of it
        assert!(all + 64 * 1024 < door::MAX_FRAME, "{all}");
    }

    #[test]
    fn a_line_of_history_is_kept_as_the_lines_in_the_file_are() {
        let line = r#"{"code":2,"problem":null,"seconds":3,"started":86400}"#;
        let kept: Kept = serde_json::from_str(line).unwrap();
        assert_eq!(serde_json::to_string(&kept).unwrap(), line);
        let run = run_of(line, None, REFUSALS_SHOWN).unwrap();
        let why = "the script reported that it failed";
        assert_eq!((run.seconds, run.problem.as_deref()), (3, Some(why)));
        assert!(run.at.ends_with("00:00 UTC"), "{}", run.at);
    }

    #[test]
    fn why_a_run_did_not_work_is_said_without_numbers_or_the_systems_words() {
        let timed_out = "the job report was stopped after 600 seconds";
        let kept = "what it left cannot be kept: No space left on device (os error 28)";
        let waiting = "what it left cannot be kept: 20 results of this job wait already";
        for (problem, code, said) in [
            (None, Some(0), None),
            (None, Some(127), Some("the script reported that it failed")),
            (None, None, Some("it was stopped before it finished")),
            (Some(timed_out), None, Some("it took too long, so the box stopped it")),
            (Some(kept), Some(0), Some("the box could not keep what it left")),
            (
                Some(waiting),
                Some(0),
                Some("too many of its results are waiting for approval"),
            ),
        ] {
            assert_eq!(in_plain_words(problem, code).as_deref(), said, "{problem:?} {code:?}");
        }
    }

    #[test]
    fn a_run_going_on_is_shown_from_when_its_start_is_written_down_until_it_ends() {
        let dir = std::env::temp_dir().join(format!("pipeosd-current-{}", std::process::id()));
        fs::create_dir_all(dir.join("stick/history")).unwrap();
        let working = Working::new(&dir.join("memory"), &dir.join("stick"));
        let seen = || {
            let (lines, started) = runs_of(&dir, &working, "report");
            (lines.len(), started)
        };
        let run = Running::begin(&dir).unwrap();
        assert_eq!(seen(), (0, None));
        let began = write_started(&dir).unwrap();
        // also when the run before it began in the same second
        assert_eq!(seen(), (0, Some(began)));
        assert_eq!(current_run(began, None, began + 90).seconds, 90);
        // once it is in the history it is no longer going on, though the job
        // is not yet done with
        run.ended(&working, "report", "{}").unwrap();
        assert_eq!(seen(), (1, None));
        drop(run);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_has_room_by_its_kind_unless_it_is_told_otherwise() {
        let of = |role: Option<&str>, room| {
            room_of(&Plan {
                role: role.map(Into::into),
                room,
                ..Plan::default()
            })
        };
        assert_eq!(of(None, None), ROOM);
        assert_eq!(of(Some("coordinator"), None), ROOM);
        assert_eq!(of(Some("builder"), None), ROLE_ROOM);
        assert_eq!(of(Some(crate::resident::JOB), None), ROLE_ROOM);
        assert_eq!(of(Some("builder"), Some(5)), 5);
        assert_eq!(size(ROOM), "2 GB");
    }

    #[test]
    fn what_a_job_keeps_counts_a_file_once_and_follows_no_link() {
        let data = std::env::temp_dir().join(format!("pipeosd-keeps-{}", std::process::id()));
        let files = data.join("jobs/report/files");
        let held = data.join("results/held/report/1");
        fs::create_dir_all(&files).unwrap();
        fs::create_dir_all(&held).unwrap();
        fs::create_dir_all(data.join("other")).unwrap();
        fs::write(data.join("other/big"), vec![1; 4 << 20]).unwrap();
        fs::write(files.join("one"), vec![1; 1 << 20]).unwrap();
        fs::write(held.join("two"), vec![1; 1 << 20]).unwrap();
        fs::hard_link(files.join("one"), files.join("again")).unwrap();
        std::os::unix::fs::symlink(data.join("other"), files.join("link")).unwrap();
        let bytes = keeps(&data, "report").unwrap();
        assert!((2 << 20..3 << 20).contains(&bytes), "{bytes}");
        assert!(room_left(&data, "report", 3 << 20).is_ok());
        let why = room_left(&data, "report", 1 << 20).unwrap_err();
        let said = in_plain_words(Some(&why), None).unwrap();
        assert!(said.starts_with("it keeps more than 1 MB on the box"), "{said}");
        fs::remove_dir_all(&data).unwrap();
    }

    #[test]
    fn a_job_is_not_begun_twice_at_once() {
        let folder = Path::new("/jobs/twice");
        let first = Running::begin(folder);
        assert!(first.is_some());
        assert!(Running::begin(folder).is_none());
        drop(first);
        assert!(Running::begin(folder).is_some());
    }

    #[test]
    fn a_job_that_is_kept_running_does_not_hold_a_restart_and_another_does() {
        let dir = std::env::temp_dir().join(format!("pipeosd-holds-{}", std::process::id()));
        let (kept, other) = (dir.join("team"), dir.join("report"));
        fs::create_dir_all(&kept).unwrap();
        fs::create_dir_all(&other).unwrap();
        let plan = Plan {
            kept: true,
            ..Plan::default()
        };
        fs::write(kept.join("plan"), serde_json::to_vec(&plan).unwrap()).unwrap();
        let mut running = BTreeSet::from([kept]);
        assert_eq!(held_by(&running), None);
        running.insert(other);
        assert_eq!(held_by(&running), Some("report".into()));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_is_run_once_for_each_time_also_when_the_box_was_off() {
        let (monday, friday) = (1_000_000, 1_400_000);
        assert!(is_time(Some(friday), monday, None));
        assert!(is_time(Some(friday), monday, Some(monday + 9)), "it was off then");
        assert!(!is_time(Some(friday), monday, Some(friday + 2)), "it has run");
        assert!(!is_time(Some(monday), friday, None), "that was before it was set");
    }
}
