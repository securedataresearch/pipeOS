//! The pages about jobs and what they leave (#386, #389). Jobs are the
//! Owner's alone: whoever writes a script decides what the box does. What a
//! job left is first seen by an Owner or a Reviewer, and by everybody once
//! one of them approved it.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use door::{Account, Decided, Decision, EgressSummary, Job, Request, Response, Role, When};

use super::Web;
use super::help::Warning;
use super::html::{esc, field, group, icon, is_owner, page_link, problem, row, warning_row};
use super::http::{Answer, Asked};
use super::pages::{moment, verdict};
use crate::asks::NOT_AN_ANSWER;
use crate::wanted::{self, Wanted};
use crate::work::{names, runs};

const DAYS: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];

/// What a new job's script starts as.
const EXAMPLE: &str =
    "#!/bin/sh\n# What this leaves in \"$RESULTS\" waits for somebody to approve it.\ndate > \"$RESULTS/hello.txt\"\n";

/// How many runs of a side are listed, the latest first: every job's 20
/// that wait fit.
const LISTED: usize = 1000;

/// How many files are read and sent at once: each is in memory whole.
const FILES_AT_ONCE: usize = 4;

/// And by one person, so that one cannot keep the others from theirs.
const FILES_EACH: usize = 2;

/// How many published runs are shown, the latest first.
const SHOWN: usize = 50;

/// How many times a job's trust was given or withdrawn are shown.
const TRUSTS_SHOWN: usize = 10;

const DAY: u64 = 24 * 60 * 60;

/// One run whose files are on the box.
struct Left {
    job: String,
    run: u64,
    files: Vec<String>,
}

pub(super) struct JobDraft<'a> {
    pub(super) job: Option<&'a Job>,
    /// It is being made, and must not take the place of one that is there.
    pub(super) new: bool,
    pub(super) name: &'a str,
    pub(super) script: &'a str,
    pub(super) when: Option<&'a When>,
    /// The end of what its last run printed.
    pub(super) printed: &'a str,
}

impl Web {
    pub(super) fn the_jobs(&self) -> Result<(Vec<Job>, PathBuf), String> {
        match self.ask(&Request::Jobs {})? {
            Response::Jobs { jobs, results } => Ok((jobs, results.into())),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    pub(super) fn jobs(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let (jobs, _) = self.the_jobs()?;
        let rows: String = jobs
            .iter()
            .map(|job| {
                let mark = match job.runs.first() {
                    Some(last) if last.problem.is_some() => icon("no", "bad"),
                    Some(_) => icon("yes", "ok"),
                    None => icon("clock", ""),
                };
                let end = format!(r#"<a class="btn" href="/jobs/one?job={}">Open</a>"#, esc(&job.name));
                match job.runs.first() {
                    Some(last) if last.problem.is_some() => {
                        warning_row(&mark, &job.name, &how(job), &end, Warning::JobFailed)
                    }
                    _ => row(&mark, &job.name, &how(job), &end),
                }
            })
            .collect();
        let new = r#"<div class="go"><a class="btn main pill" href="/jobs/one">New job</a></div>"#.to_string()
            + &self.writing_on_jobs();
        let body = if jobs.is_empty() {
            problem(why, Warning::JobRefused)
                + &verdict(
                    &icon("clock", "big"),
                    "No jobs yet",
                    "A job is a script that the box runs at the times you choose.",
                )
                + &new
        } else {
            problem(why, Warning::JobRefused) + &group("Jobs", &rows, "") + &new
        };
        Ok(Answer::page(200, self.page(who, "/jobs", "Jobs", &body)))
    }

    /// One job to look at and change, or a new one.
    pub(super) fn one_job(&self, who: &Account, name: &str, why: &str) -> Result<Answer, String> {
        if name.is_empty() {
            let draft = JobDraft {
                printed: "",
                job: None,
                new: true,
                name: "",
                script: EXAMPLE,
                when: None,
            };
            return Ok(self.job_form(who, &draft, why));
        }
        let (jobs, _) = self.the_jobs()?;
        let Some(job) = jobs.into_iter().find(|job| job.name == name) else {
            return self.jobs(who, &format!("there is no job {name}"));
        };
        let (script, printed) = match self.ask(&Request::Script { job: name.into() })? {
            Response::Script { script, printed } => (script, printed),
            _ => return Err(NOT_AN_ANSWER.into()),
        };
        let draft = JobDraft {
            printed: &printed,
            job: Some(&job),
            new: false,
            name,
            script: &script,
            when: job.when.as_ref(),
        };
        Ok(self.job_form(who, &draft, why))
    }

    pub(super) fn job_form(&self, who: &Account, draft: &JobDraft<'_>, why: &str) -> Answer {
        self.job_form_after(who, draft, &problem(why, Warning::JobRefused))
    }

    /// The form, under `above`.
    pub(super) fn job_form_after(&self, who: &Account, draft: &JobDraft<'_>, above: &str) -> Answer {
        let (job, name, script, when) = (draft.job, draft.name, draft.script, draft.when);
        let fixed = if job.is_some() { "readonly" } else { "autofocus" };
        let more = format!(r#"autocapitalize="none" spellcheck="false" maxlength="63" {fixed}"#);
        let mut what = field("Name", "job", "text", name, &more);
        // the first line end in a text area is not part of what is in it
        what += &format!(
            r#"<li><label class="entry"><span>Script</span><textarea name="script" rows="10" required spellcheck="false" autocapitalize="none">{}{}</textarea></label></li>"#,
            "\n",
            esc(script)
        );
        let days: String = DAYS
            .iter()
            .enumerate()
            .map(|(number, day)| {
                let on = when.is_some_and(|when| when.days.iter().any(|on| usize::from(*on) == number));
                let on = if on { " checked" } else { "" };
                format!(
                    r#"<li><label class="row"><span class="text"><b>{day}</b></span><input type="checkbox" name="day{number}"{on}></label></li>"#
                )
            })
            .collect();
        let time = when.map_or("09:00".into(), |when| format!("{:02}:{:02}", when.hour, when.minute));
        let zone = when.map_or("UTC", |when| &when.zone);
        let times = field("Time", "time", "time", &time, "")
            + &field(
                "Time zone",
                "zone",
                "text",
                zone,
                r#"spellcheck="false" maxlength="64""#,
            );
        // the page puts this device's own zone in a new one
        let new = if when.is_none() { " data-zone" } else { "" };
        if draft.new {
            what += r#"<input type="hidden" name="new" value="yes">"#;
        }
        let mut body = above.to_string()
            + &format!(
                r#"<form method="post" action="/jobs/save" class="form"{new}>{}{}{}<div class="go"><button class="btn main pill">Save</button></div></form>"#,
                group(
                    "What it runs",
                    &what,
                    "It runs as a user of its own, for ten minutes at most."
                ),
                group("Days", &days, "With no day ticked it runs only when you press Run now."),
                group("At", &times, "It stays the same local time when the clocks change."),
            );
        // what the job says for itself: a role that waits for an Owner says
        // for what, and this is where an Owner reads it
        if !draft.printed.trim().is_empty() {
            let lines: String = draft
                .printed
                .trim()
                .lines()
                .map(|line| format!("<li><span class=\"text\"><small>{}</small></span></li>", esc(line)))
                .collect();
            body += &group(
                "What it last printed",
                &lines,
                "The end of it, from its last run or the one going on now.",
            );
        }
        if let Some(job) = job {
            let asks = self.asks_of(std::slice::from_ref(job), &format!("/jobs/one?job={}", job.name));
            if !asks.is_empty() {
                body = group("Needs you", &asks, "") + &body;
            }
            let (_, folder) = self.the_jobs().unwrap_or_default();
            let decisions = fs::read_to_string(folder.join("decisions")).unwrap_or_default();
            let failed = job.runs.first().is_some_and(|last| last.problem.is_some());
            if failed && !job.kept && !job.running {
                body += &self.ask_to_look(&job.name);
            }
            body += &about(job, &trusts(&decisions, &job.name));
        }
        Answer::page(200, self.page(who, "/jobs", "Jobs", &body))
    }

    pub(super) fn save_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let job = door::job_name(asked.typed("job"));
        let script = asked.typed("script");
        let new = !asked.typed("new").is_empty();
        let days: Vec<u8> = (0..7)
            .filter(|day| !asked.typed(&format!("day{day}")).is_empty())
            .collect();
        let again = |when: Option<&When>, why: &str| {
            let draft = JobDraft {
                printed: "",
                job: None,
                new,
                name: &job,
                script,
                when,
            };
            Ok(self.job_form(who, &draft, why))
        };
        let when = match door::job_time(asked.typed("time")) {
            _ if days.is_empty() => None,
            Some((hour, minute)) => Some(When {
                days,
                hour,
                minute,
                zone: asked.typed("zone").trim().into(),
            }),
            None => return again(None, "that is not a time of day"),
        };
        let save = Request::SetJob {
            job: job.clone(),
            script: script.into(),
            new,
        };
        if let Err(why) = door::check_script(script).and_then(|()| self.ask(&save).map(drop)) {
            return again(when.as_ref(), &why);
        }
        let schedule = Request::SetSchedule { job: job.clone(), when };
        if let Err(why) = self.ask(&schedule) {
            return self.one_job(who, &job, &format!("the script was saved, but not when it runs: {why}"));
        }
        Ok(Answer::go_to(&format!("/jobs/one?job={job}")))
    }

    /// Starts a job and does not wait for it.
    pub(super) fn run_job(&self, who: &Account, job: &str) -> Result<Answer, String> {
        if !self.the_jobs()?.0.iter().any(|one| one.name == job) {
            return self.jobs(who, "there is no such job");
        }
        let (door, request) = (self.door.clone(), Request::RunJob { job: job.into() });
        let run = move || {
            // how it went is in the job's history
            let _ = door.ask_within(&request, door::JOB_LIMIT + 2 * door::TIMEOUT);
        };
        std::thread::Builder::new().spawn(run).map_err(|e| e.to_string())?;
        // most scripts are done by the time the page is there
        std::thread::sleep(std::time::Duration::from_millis(700));
        Ok(Answer::go_to(&format!("/jobs/one?job={job}")))
    }

    pub(super) fn trust_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let job = asked.typed("job");
        let trust = Request::SetTrusted {
            job: job.into(),
            trusted: asked.typed("trusted") == "yes",
            by: who.name.clone(),
        };
        match self.ask(&trust) {
            Ok(_) => Ok(Answer::go_to(&format!("/jobs/one?job={job}"))),
            Err(why) => self.one_job(who, job, &why),
        }
    }

    /// Whether what is approved goes among the office's files too.
    pub(super) fn job_to_files(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let job = asked.typed("job");
        let request = Request::SetToFiles {
            job: job.into(),
            to_files: asked.typed("to-files") == "yes",
            by: who.name.clone(),
        };
        match self.ask(&request) {
            Ok(_) => Ok(Answer::go_to(&format!("/jobs/one?job={job}"))),
            Err(why) => self.one_job(who, job, &why),
        }
    }

    /// Whether the box keeps a job running, and the keys it is handed.
    pub(super) fn keep_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let job = asked.typed("job");
        let keys = door::KEYS.iter().filter(|key| asked.typed(key.0) == "on");
        let keep = Request::SetKept {
            job: job.into(),
            kept: asked.typed("kept") == "on",
            keys: keys.map(|key| key.0.to_string()).collect(),
            by: who.name.clone(),
        };
        match self.ask(&keep) {
            Ok(_) => Ok(Answer::go_to(&format!("/jobs/one?job={job}"))),
            Err(why) => self.one_job(who, job, &why),
        }
    }

    /// What jobs asked to reach and were refused, each a row with its two
    /// answers. `back` is the page to show afterwards.
    pub(super) fn asks_of(&self, jobs: &[Job], back: &str) -> String {
        let not_now = super::held(&self.not_now);
        let rows = jobs.iter().flat_map(wanted::of).filter(|one| !not_now.contains(one)).map(|one| {
            let hidden = format!(
                r#"<input type="hidden" name="job" value="{}"><input type="hidden" name="site" value="{}"><input type="hidden" name="older" value="{}"><input type="hidden" name="back" value="{}">"#,
                esc(&one.job),
                esc(&one.site),
                if one.older { "yes" } else { "" },
                esc(back),
            );
            let end = format!(
                r#"<form method="post" action="/jobs/not-now">{hidden}<button class="btn">Not now</button></form><form method="post" action="/jobs/allow">{hidden}<button class="btn main">Allow</button></form>"#
            );
            let second = "It was stopped when it last ran. Allow it if this job should use that site.";
            warning_row(&icon("world", ""), &one.sentence(), second, &end, Warning::SiteRefused)
        });
        rows.collect()
    }

    /// The page an answer leads back to: one of this box's own.
    fn back(asked: &Asked) -> String {
        match asked.typed("back") {
            back if back.strip_prefix("/jobs/one?job=").is_some_and(|job| {
                !job.is_empty() && job.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
            }) =>
            {
                back.into()
            }
            _ => "/".into(),
        }
    }

    pub(super) fn allow_site(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let (name, site) = (asked.typed("job"), asked.typed("site"));
        let Some(job) = self.the_jobs()?.0.into_iter().find(|job| job.name == name) else {
            return self.jobs(who, "there is no such job");
        };
        match wanted::allow(&|request| self.ask(request), &job, site, &who.name) {
            Ok(()) => Ok(Answer::go_to(&Self::back(asked))),
            Err(why) => self.one_job(who, name, &why),
        }
    }

    /// Not now: it is asked again when the job next asks, or the box starts.
    pub(super) fn not_now(&self, asked: &Asked) -> Answer {
        let mut not_now = super::held(&self.not_now);
        if not_now.len() < 1000 {
            not_now.insert(Wanted {
                job: asked.typed("job").into(),
                site: asked.typed("site").into(),
                older: asked.typed("older") == "yes",
            });
        }
        Answer::go_to(&Self::back(asked))
    }

    pub(super) fn forget_site(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let (name, site) = (asked.typed("job"), asked.typed("site"));
        let Some(job) = self.the_jobs()?.0.into_iter().find(|job| job.name == name) else {
            return self.jobs(who, "there is no such job");
        };
        let done = if site.is_empty() {
            let older = Request::SetJobTls12 {
                job: name.into(),
                allow_tls12: false,
                by: who.name.clone(),
            };
            self.ask(&older).map(|_| ())
        } else {
            wanted::forget(&|request| self.ask(request), &job, site, &who.name)
        };
        match done {
            // from "What leaves this box", back to it
            Ok(()) if asked.typed("back") == "/leaving" => Ok(Answer::go_to("/leaving")),
            Ok(()) => Ok(Answer::go_to(&format!("/jobs/one?job={name}"))),
            Err(why) => self.one_job(who, name, &why),
        }
    }

    pub(super) fn remove_job(&self, who: &Account, job: &str) -> Result<Answer, String> {
        match self.ask(&Request::RemoveJob { job: job.into() }) {
            Ok(_) => Ok(Answer::go_to("/jobs")),
            Err(why) => self.jobs(who, &why),
        }
    }

    // ---- what they left

    pub(super) fn results(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let (jobs, folder) = self.the_jobs()?;
        let mut body = problem(why, Warning::ResultRefused);
        if who.role != Role::Viewer {
            let waiting = left(&folder.join("held"));
            for one in &waiting {
                let to_files = jobs.iter().any(|job| job.name == one.job && job.to_files);
                body += &waits(&folder, one, to_files);
            }
            if waiting.is_empty() {
                body += &group(
                    "Waiting for approval",
                    &row(&icon("yes", "ok"), "Nothing waits", "", ""),
                    "",
                );
            }
        }
        let decisions = fs::read_to_string(folder.join("decisions")).unwrap_or_default();
        let published = left(&folder.join("published"));
        for one in published.iter().take(SHOWN) {
            let by = match approved_by(&decisions, one) {
                Some((by, when)) => format!("Approved by {by}, {}", moment(when)),
                None => "Published by itself: an Owner trusts this job".into(),
            };
            let rows = files(one, "/results/file") + &egress_rows(&folder, one);
            body += &group(&title(one), &rows, &by);
        }
        if published.is_empty() {
            body += &group("Published", &row(&icon("file", ""), "Nothing yet", "", ""), "");
        } else if is_owner(who) {
            let choose = r#"<a class="btn" href="/results/old">Choose</a>"#;
            let old = row(
                &icon("clock", ""),
                "Clear old results",
                "Nothing is cleared by itself",
                choose,
            );
            body += &group("Room on the box", &old, "");
        }
        Ok(Answer::page(200, self.page(who, "/results", "Results", &body)))
    }

    pub(super) fn decide(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let Ok(run) = asked.typed("run").parse() else {
            return self.results(who, "there is no such result");
        };
        let decide = Request::Decide {
            job: asked.typed("job").into(),
            run,
            approve: asked.path == "/results/approve",
            by: who.name.clone(),
        };
        match self.ask(&decide) {
            Ok(_) => Ok(Answer::go_to("/results")),
            Err(why) => self.results(who, &why),
        }
    }

    /// How many published results each job has that are older than each of
    /// the times there are to choose from, and a button that clears them.
    pub(super) fn old_results(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let (_, folder) = self.the_jobs()?;
        let published = folder.join("published");
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut jobs = names(&published);
        jobs.sort();
        let mut body = problem(why, Warning::ResultRefused);
        let mut any = false;
        for job in jobs {
            let runs: Vec<u64> = names(&published.join(&job))
                .iter()
                .filter_map(|run| run.parse().ok())
                .collect();
            if runs.is_empty() {
                continue;
            }
            any = true;
            // the time goes with the button, so that what is cleared is what
            // was counted, however long the page was open
            let rows: String = [
                ("Older than a month", now.saturating_sub(30 * DAY)),
                ("Older than a year", now.saturating_sub(365 * DAY)),
                ("All of them", now + 1),
            ]
            .into_iter()
            .map(|(name, before)| clear_row(&job, name, before, runs.iter().filter(|run| **run < before).count()))
            .collect();
            body += &group(
                &format!("{job}: {} published", counted(runs.len())),
                &rows,
                "What you clear is gone for good: its files cannot be brought back. What still waits for approval is never cleared.",
            );
        }
        if !any {
            let none = row(&icon("file", ""), "Nothing is published", "", "");
            body += &group("Old results", &none, "");
        }
        Ok(Answer::page(
            200,
            self.page(who, "/results", "Clear old results", &body),
        ))
    }

    pub(super) fn clear_results(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let Ok(before) = asked.typed("before").parse() else {
            return self.old_results(who, "choose how old");
        };
        let clear = Request::ClearResults {
            job: asked.typed("job").into(),
            before,
            by: who.name.clone(),
        };
        match self.ask(&clear) {
            Ok(_) => Ok(Answer::go_to("/results/old")),
            Err(why) => self.old_results(who, &why),
        }
    }

    /// One file. `side` is `held` or `published`.
    pub(super) fn result_file(&self, who: &Account, side: &str, asked: &Asked) -> Result<Answer, String> {
        let Some([sending, mine]) = self.may_send(who) else {
            return Ok(super::pages::sorry(
                429,
                "Many files are being fetched. Try again in a moment.",
            ));
        };
        let (_, folder) = self.the_jobs()?;
        let (job, run, name) = (asked.typed("job"), asked.typed("run"), asked.typed("name"));
        // only what is in the list: nothing that was typed becomes a path
        let listed = left(&folder.join(side))
            .into_iter()
            .find(|one| one.job == job && one.run.to_string() == run && one.files.iter().any(|file| file == name));
        let Some(one) = listed else {
            return self.results(who, "that file is not there any more");
        };
        let path = folder.join(side).join(&one.job).join(one.run.to_string()).join(name);
        let body = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(a_file(name, body).holding(sending).holding(mine))
    }

    /// What a file on its way to a browser holds, or nothing when many are:
    /// counted by how many hold it, all in all and this person's.
    pub(super) fn may_send(&self, who: &Account) -> Option<[std::sync::Arc<()>; 2]> {
        let sending = self.sending.clone();
        let mine = {
            let mut each = super::held(&self.sending_each);
            each.retain(|_, held| std::sync::Arc::strong_count(held) > 1);
            each.entry(who.name.clone()).or_default().clone()
        };
        let many = std::sync::Arc::strong_count(&sending) > FILES_AT_ONCE + 1
            || std::sync::Arc::strong_count(&mine) > FILES_EACH + 1;
        (!many).then_some([sending, mine])
    }
}

/// A file as a browser is given it: text to read, anything else to keep.
pub(super) fn a_file(name: &str, body: Vec<u8>) -> Answer {
    let ending = name
        .rsplit_once('.')
        .map_or("", |(_, ending)| ending)
        .to_ascii_lowercase();
    let is_text = matches!(ending.as_str(), "txt" | "csv" | "md" | "log" | "json");
    if is_text && std::str::from_utf8(&body).is_ok() {
        Answer::file("text/plain; charset=utf-8", body)
    } else {
        let name = format!("attachment; filename*=UTF-8''{}", encoded(name));
        Answer::file("application/octet-stream", body).with("Content-Disposition", name)
    }
}

/// When it runs, and how it last went, in a line.
fn how(job: &Job) -> String {
    let next = match &job.next {
        Some(next) => format!("Next {next}"),
        None => "Runs when you press Run now".into(),
    };
    let last = match job.runs.first() {
        _ if job.running => "running now".into(),
        None => "has not run yet".into(),
        Some(last) => match &last.problem {
            None => format!("last {}, worked", last.at),
            Some(why) => format!("last {}, did not work: {why}", last.at),
        },
    };
    format!("{next}; {last}")
}

/// How long a run took, as people say it.
fn lasted(seconds: u64) -> String {
    let count = |number: u64, what: &str| format!("{number} {what}{}", if number == 1 { "" } else { "s" });
    let both = |first: String, rest: u64, what: &str| match rest {
        0 => first,
        _ => format!("{first} {}", count(rest, what)),
    };
    match seconds {
        0 => "less than a second".into(),
        1..60 => count(seconds, "second"),
        60..3600 => both(count(seconds / 60, "minute"), seconds % 60, "second"),
        _ => both(count(seconds / 3600, "hour"), seconds / 60 % 60, "minute"),
    }
}

fn counted(results: usize) -> String {
    format!("{results} result{}", if results == 1 { "" } else { "s" })
}

/// One choice of how old, with how many that is and the button that clears
/// them.
fn clear_row(job: &str, name: &str, before: u64, many: usize) -> String {
    if many == 0 {
        return row(&icon("clock", ""), name, "None", "");
    }
    let many = counted(many);
    let job = esc(job);
    let end = format!(
        r#"<form method="post" action="/results/clear" data-sure="Clear {many} of {job}?" data-lost="Their files are gone for good."><input type="hidden" name="job" value="{job}"><input type="hidden" name="before" value="{before}"><button class="btn">Clear</button></form>"#
    );
    row(&icon("clock", ""), name, &many, &end)
}

/// Who trusted a job or had its results put in the office's files, and who
/// withdrew that, the latest first.
fn trusts(decisions: &str, job: &str) -> String {
    let lines = decisions.lines().rev();
    let lines = lines.filter_map(|line| serde_json::from_str::<Decision>(line).ok());
    lines
        .filter(|line| line.job == job)
        .filter_map(|line| {
            let what = match line.did {
                Decided::Trusted => "Trusted",
                Decided::NotTrusted => "Trust withdrawn",
                Decided::ToFiles => "Put in Office files, as asked",
                Decided::NotToFiles => "No longer put in Office files, as asked",
                _ => return None,
            };
            let said = format!("{what} by {}", line.by);
            Some(row(&icon("person", ""), &said, &moment(line.when), ""))
        })
        .take(TRUSTS_SHOWN)
        .collect()
}

/// Under the form: how it went, and what else there is to do with it.
fn about(job: &Job, trusts: &str) -> String {
    let name = esc(&job.name);
    let press = |to: &str, more: &str, hidden: &str, button: &str| {
        format!(
            r#"<form method="post" action="{to}"{more}><input type="hidden" name="job" value="{name}">{hidden}<button class="btn">{button}</button></form>"#
        )
    };
    let mut runs: String = job
        .runs
        .iter()
        .map(|run| {
            let (mark, how) = match &run.problem {
                None => (icon("yes", "ok"), "Worked".to_string()),
                Some(why) => (icon("no", "bad"), format!("Did not work: {why}")),
            };
            let network = on_the_network(&run.network).join(". ");
            let network = if network.is_empty() {
                network
            } else {
                format!(". {network}")
            };
            let second = format!("{how}. Took {}{network}", lasted(run.seconds));
            let name = format!("Started {}", run.at);
            match run.problem {
                Some(_) => warning_row(&mark, &name, &second, "", Warning::JobFailed),
                None => row(&mark, &name, &second, ""),
            }
        })
        .collect();
    if let Some(run) = &job.current {
        let second = format!("Still running, {} so far", lasted(run.seconds));
        runs = row(&icon("clock", ""), &format!("Started {}", run.at), &second, "") + &runs;
    }
    if runs.is_empty() {
        runs = row(&icon("clock", ""), "It has not run yet", "", "");
    }
    let now = if job.running {
        "Running now".into()
    } else {
        press("/jobs/run", "", "", "Run now")
    };
    let (is, turn, button) = if job.trusted {
        ("What it leaves is published at once", "no", "Hold results")
    } else {
        ("What it leaves waits for somebody to approve it", "yes", "Trust it")
    };
    let trusted = format!(r#"<input type="hidden" name="trusted" value="{turn}">"#);
    let (put, turn, put_button) = if job.to_files {
        let put = format!("What is approved is put there too, with {} before its name", job.name);
        (put, "no", "Stop")
    } else {
        (
            "What is approved is on the Results page only".into(),
            "yes",
            "Put it there too",
        )
    };
    let to_files = format!(r#"<input type="hidden" name="to-files" value="{turn}">"#);
    let mut reaches: String = job
        .egress
        .hosts
        .iter()
        .map(|site| {
            let hidden = format!(r#"<input type="hidden" name="site" value="{}">"#, esc(site));
            let where_ = if door::in_the_office(site) {
                "In this office"
            } else {
                ""
            };
            row(
                &icon("world", ""),
                site,
                where_,
                &press("/jobs/forget", "", &hidden, "Stop"),
            )
        })
        .collect();
    if job.egress.allow_tls12 {
        reaches += &row(
            &icon("key", ""),
            "Sites that protect what is sent in an older way",
            "",
            &press("/jobs/forget", "", "", "Stop"),
        );
    }
    let hint = if reaches.is_empty() {
        reaches = row(&icon("yes", "ok"), "Nothing", "", "");
        "When it asks for a site, the box's first page asks you."
    } else {
        "It reaches these sites and no other."
    };
    let remove = format!(
        r#" data-sure="Remove {name}?" data-lost="Its script, its files and what waits for approval are erased. What it published stays.""#
    );
    let tick = |field: &str, on: bool, text: &str, second: &str| {
        format!(
            r#"<li><label class="row"><input type="checkbox" name="{field}"{}><span class="text"><b>{}</b><small>{}</small></span></label></li>"#,
            if on { " checked" } else { "" },
            esc(text),
            esc(second)
        )
    };
    let mut always = tick(
        "kept",
        job.kept,
        "Keep it running",
        "The box starts it again each time it ends. Its schedule is not used.",
    );
    for (key, called) in door::KEYS {
        let has = job.keys.iter().any(|one| one == key);
        always += &tick(key, has, &format!("Hand it the {called} key"), "From the Secrets page");
    }
    let always = format!(
        r#"<form method="post" action="/jobs/kept" class="form"><input type="hidden" name="job" value="{name}">{}<div class="go"><button class="btn">Save</button></div></form>"#,
        group("All the time, and with keys", &always, "")
    );
    let trusts = if trusts.is_empty() {
        String::new()
    } else {
        group(
            "Who decided about its results",
            trusts,
            "While a job is trusted, what it leaves is published with nobody looking at it first.",
        )
    };
    group("Recent runs", &runs, "")
        + &group("On the network it may reach", &reaches, hint)
        + &always
        + &group(
            "This job",
            &(row(&icon("clock", ""), "Run it", "Beside its schedule", &now)
                + &row(
                    &icon("person", ""),
                    "Approval",
                    is,
                    &press("/jobs/trust", "", &trusted, button),
                )
                + &row(
                    &icon("file", ""),
                    "Office files",
                    &put,
                    &press("/jobs/to-files", "", &to_files, put_button),
                )
                + &row(
                    &icon("no", ""),
                    "Remove it",
                    "",
                    &press("/jobs/remove", &remove, "", "Remove"),
                )),
            "",
        )
        + &trusts
}

fn title(one: &Left) -> String {
    format!("{}, {}", one.job, moment(one.run))
}

fn files(one: &Left, at: &str) -> String {
    let links = one.files.iter().map(|name| {
        let to = format!("{at}?job={}&run={}&name={}", one.job, one.run, encoded(name));
        page_link(&icon("file", ""), name, &to)
    });
    links.collect()
}

fn waits(folder: &Path, one: &Left, to_files: bool) -> String {
    let hidden = format!(
        r#"<input type="hidden" name="job" value="{}"><input type="hidden" name="run" value="{}">"#,
        esc(&one.job),
        one.run
    );
    let rows = files(one, "/results/waiting") + &egress_rows(folder, one);
    let hint = if to_files {
        "Once approved, these are also put in Office files, where every job can read them."
    } else {
        ""
    };
    group(&format!("{} waits for approval", title(one)), &rows, hint)
        + &format!(
            r#"<div class="answers"><form method="post" action="/results/reject" data-sure="Reject this result?" data-lost="Its files are erased.">{hidden}<button class="btn">Reject</button></form><form method="post" action="/results/approve">{hidden}<button class="btn main">Approve</button></form></div>"#
        )
}

/// What a run did on the network, in sentences: what went to each site
/// and came back, and what was refused. None when it did nothing there.
fn on_the_network(summary: &EgressSummary) -> Vec<String> {
    let mut said = Vec::new();
    let sites: Vec<String> = summary
        .allowed
        .iter()
        .map(|site| {
            format!(
                "{} to {} and {} back",
                size(site.bytes_sent),
                site.host,
                size(site.bytes_received)
            )
        })
        .collect();
    if !sites.is_empty() {
        said.push(format!("Sent {}", sites.join(", ")));
    }
    if !summary.blocked.is_empty() {
        said.push(format!("Refused: {}", summary.blocked.join(", ")));
    }
    said
}

/// A number of bytes, as people say it.
pub(super) fn size(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{} kB", bytes / 1_000),
        _ => format!("{} MB", bytes / 1_000_000),
    }
}

/// What the run that left these results did on the network, for whoever
/// decides about them.
fn egress_rows(folder: &Path, one: &Left) -> String {
    let path = folder.join("meta").join(&one.job).join(format!("{}.json", one.run));
    let Some(summary) = fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<EgressSummary>(&bytes).ok())
    else {
        return String::new();
    };
    match on_the_network(&summary).as_slice() {
        [] => row(&icon("world", ""), "Network", "It reached nothing", ""),
        said if summary.blocked.is_empty() => row(&icon("world", ""), "Network", &said.join(". "), ""),
        said => warning_row(
            &icon("world", ""),
            "Network",
            &said.join(". "),
            "",
            Warning::SiteRefused,
        ),
    }
}

/// The runs in a folder, the latest first. What has a name that `pipeosd`
/// gives nothing is not one.
fn left(side: &Path) -> Vec<Left> {
    let files = |(run, job): (u64, String)| {
        let mut files = names(&side.join(&job).join(run.to_string()));
        files.sort();
        Left { job, run, files }
    };
    // the older ones are on the box still, and not looked into
    runs(side, LISTED).into_iter().map(files).collect()
}

/// Who approved it, and when.
fn approved_by(decisions: &str, one: &Left) -> Option<(String, u64)> {
    let lines = decisions.lines().rev();
    let mut lines = lines.filter_map(|line| serde_json::from_str::<Decision>(line).ok());
    let line = lines.find(|line| line.job == one.job && line.run == Some(one.run) && line.did == Decided::Approved)?;
    Some((line.by, line.when))
}

/// Text as it is written in an address.
pub(super) fn encoded(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(char::from(byte)),
            other => out += &format!("%{other:02X}"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn how_long_a_run_took_is_said_in_words() {
        let said = [0, 1, 59, 60, 125, 3600, 3725].map(lasted);
        let right = [
            "less than a second",
            "1 second",
            "59 seconds",
            "1 minute",
            "2 minutes 5 seconds",
            "1 hour",
            "1 hour 2 minutes",
        ];
        assert_eq!(said, right);
    }
}
