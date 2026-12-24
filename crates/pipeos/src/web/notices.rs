//! The notices on Home for what went wrong (#394): a job that failed, a
//! version that was rejected, and a disk with no room left; and for a job
//! that waits for a key (#386). Each is read from what the box keeps, and is
//! there for as long as that says so.
//!
//! And the list `pipeosd` keeps of what happened, so that what is over by the
//! time somebody looks is not lost: on Home what is over and new to them, and
//! on a page of its own all of it.

use std::path::Path;

use door::{Account, Job, Notice, Noticed, Request, Response};

use super::Web;
use super::help::Warning;
use super::html::{esc, group, icon, is_owner, page_link, row, warning_row};
use super::http::{Answer, Asked};
use super::jobs::size;
use super::pages::{moment, small_form};
use crate::asks::NOT_AN_ANSWER;
use crate::work::{nearly_full, room};

/// The most of what is new that Home lists.
const ON_HOME: usize = 10;

/// What happened, in a few words, as it is said while it goes on or after;
/// nothing if this person's role does not show it.
fn said(who: &Account, what: &Noticed, going: bool) -> Option<String> {
    let is = if going { "is" } else { "was" };
    Some(match what {
        Noticed::JobFailed { job } => format!("The job {job} did not work"),
        // only an Owner can type a key in
        Noticed::KeyWaits { job } if is_owner(who) => {
            format!("The job {job} {} for a key", if going { "waits" } else { "waited" })
        }
        Noticed::KeyWaits { .. } => return None,
        Noticed::DiskFull {} => format!("The disk {is} nearly full"),
        Noticed::Rejected { version } => format!("Version {version} was rejected"),
        Noticed::BackupFailed {} => "A backup did not work".into(),
        Noticed::ClockWrong {} => format!("The clock {is} wrong"),
        Noticed::Unwell {} => "The box did not pass its health check".into(),
        Noticed::Silent { name } => format!("{name} {is} not answering"),
        Noticed::Summary { items, .. } => {
            let count = items.iter().filter(|one| said(who, one, true).is_some()).count();
            match count {
                0 => return None,
                1 => "Daily summary: 1 thing needed attention".into(),
                _ => format!("Daily summary: {count} things needed attention"),
            }
        }
    })
}

/// The row for one entry. Why is said to an Owner only.
fn entry(who: &Account, notice: &Notice) -> Option<String> {
    let going = notice.over.is_none();
    let name = said(who, &notice.what, going)?;
    let at = moment(notice.at);
    let second = match (&notice.what, notice.over) {
        (Noticed::Summary { items, more }, _) => {
            // as it was that day
            let mut all: Vec<String> = items.iter().filter_map(|one| said(who, one, false)).collect();
            if *more > 0 {
                all.push(format!("and {more} more"));
            }
            format!("{at}. {}", all.join("; "))
        }
        (_, None) => format!("Since {at}. Still going on"),
        (_, Some(over)) => format!("{at}. Over since {}", moment(over)),
    };
    let second = match &notice.why {
        Some(why) if is_owner(who) => format!("{second}. {why}"),
        _ => second,
    };
    let picture = match notice.what {
        Noticed::Summary { .. } => icon("clock", ""),
        _ if going => icon("no", "bad"),
        _ => icon("yes", "ok"),
    };
    Some(row(&picture, &name, &second, ""))
}

/// One row for each job whose last run did not work. Why is said to an
/// Owner only: it can name files.
pub(super) fn failed_jobs(who: &Account, jobs: &[Job]) -> String {
    let rows = jobs.iter().filter_map(|job| {
        let last = job.runs.first()?;
        let why = last.problem.as_ref()?;
        let (second, end) = if is_owner(who) {
            let open = format!(r#"<a class="btn" href="/jobs/one?job={}">Open</a>"#, esc(&job.name));
            (format!("{}: {why}", last.at), open)
        } else {
            (last.at.clone(), String::new())
        };
        let name = format!("The job {} did not work", job.name);
        Some(warning_row(
            &icon("no", "bad"),
            &name,
            &second,
            &end,
            Warning::JobFailed,
        ))
    });
    rows.collect()
}

/// One row for each job that waits for a key, for an Owner, who alone can
/// type it in. It is one row however often the job has run meanwhile.
pub(super) fn waiting_jobs(jobs: &[Job]) -> String {
    let rows = jobs.iter().filter_map(|job| {
        let (last, first) = job.waits.split_last()?;
        let (needs, them) = if first.is_empty() {
            (last.clone(), "it")
        } else {
            (format!("{} and {last}", first.join(", ")), "them")
        };
        let name = format!("The job {} waits for a key", job.name);
        let second = format!("It needs {needs}. Type {them} in on the Secrets page.");
        let end = r#"<a class="btn" href="/secrets">See secrets</a>"#;
        Some(warning_row(&icon("key", ""), &name, &second, end, Warning::KeyMissing))
    });
    rows.collect()
}

/// A row if the disk that holds `folder`, on the data volume, has less than
/// a twentieth of its room left.
pub(super) fn full_disk(who: &Account, folder: &Path) -> String {
    let Some((free, whole)) = room(folder) else {
        return String::new();
    };
    if !nearly_full(free, whole) {
        return String::new();
    }
    let name = if free == 0 {
        "The disk is full"
    } else {
        "The disk is nearly full"
    };
    let second = format!(
        "{} is left of {}. Delete what is no longer needed.",
        size(free),
        size(whole)
    );
    let end = if is_owner(who) {
        r#"<a class="btn" href="/files">See files</a>"#
    } else {
        ""
    };
    warning_row(&icon("no", "bad"), name, &second, end, Warning::DiskFull)
}

impl Web {
    /// The list as the box keeps it, the newest first, and the highest
    /// number this person has seen. With `upto` they have now seen that far.
    fn kept_notices(&self, who: &Account, upto: Option<u64>) -> Result<(Vec<Notice>, u64), String> {
        let person = who.name.clone();
        let ask = match upto {
            Some(upto) => Request::NoticesSeen { person, upto },
            None => Request::Notices { person },
        };
        match self.ask(&ask)? {
            Response::Notices { notices, seen } => Ok((notices, seen)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// What happened and is over since this person last pressed "Seen". What
    /// still goes on is above it, under what needs them.
    pub(super) fn since_seen(&self, who: &Account) -> String {
        let Ok((notices, seen)) = self.kept_notices(who, None) else {
            return String::new();
        };
        let upto = notices.iter().map(|one| one.id).max().unwrap_or(0);
        let new: Vec<String> = notices
            .iter()
            .filter(|one| one.id > seen && one.over.is_some())
            .filter_map(|one| entry(who, one))
            .collect();
        if new.is_empty() {
            return String::new();
        }
        let hint = match new.len().saturating_sub(ON_HOME) {
            0 => String::new(),
            more => format!("And {more} more under All notices."),
        };
        let rows: String = new.into_iter().take(ON_HOME).collect();
        let upto = format!(r#"<input type="hidden" name="upto" value="{upto}">"#);
        group("Since you last looked", &rows, &hint) + &small_form("/notices/seen", &upto, "Seen")
    }

    /// The way from Home to the whole list.
    pub(super) fn all_notices_link() -> String {
        group("", &page_link(&icon("clock", ""), "All notices", "/notices"), "")
    }

    /// The whole list, the newest first.
    pub(super) fn notices_page(&self, who: &Account) -> Result<Answer, String> {
        let (notices, _) = self.kept_notices(who, None)?;
        let rows: String = notices.iter().filter_map(|one| entry(who, one)).collect();
        let body = if rows.is_empty() {
            group("", &row(&icon("yes", "ok"), "Nothing has gone wrong", "", ""), "")
        } else {
            let hint = "The newest first. The box keeps the last 100: the oldest go first, and nothing that is still going on.";
            group("", &rows, hint)
        };
        Ok(Answer::page(200, self.page(who, "/notices", "Notices", &body)))
    }

    pub(super) fn seen(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let upto = asked.typed("upto").parse().unwrap_or(0);
        self.kept_notices(who, Some(upto))?;
        Ok(Answer::go_to("/"))
    }

    /// Tells `pipeosd` which boxes are not answering, which only the
    /// dashboard hears, so that it is written down with nobody looking.
    pub(super) fn note_silent_boxes(&self) {
        if !self.boxes.has_listened() {
            return;
        }
        let members = self.boxes.members();
        let names = members
            .iter()
            .filter(|one| !one.up)
            .map(|one| one.name.clone())
            .collect();
        if let Err(why) = self.ask(&Request::SilentBoxes { names }) {
            eprintln!("pipeos: which boxes are silent was not noted: {why}");
        }
    }

    /// A row if the version tried last did not stay.
    pub(super) fn rejected_update(&self, who: &Account) -> String {
        let Ok(Response::Versions { running, tried, .. }) = self.ask(&Request::Versions {}) else {
            return String::new();
        };
        let Some(last) = tried.last().filter(|last| !last.kept) else {
            return String::new();
        };
        let mut second = format!("The box is on {running}");
        if is_owner(who)
            && let Some(why) = &last.reason
        {
            second = format!("{why}. {second}");
        }
        let name = format!("Version {} was rejected", last.version);
        let end = r#"<a class="btn" href="/updates">See updates</a>"#;
        warning_row(&icon("no", "bad"), &name, &second, end, Warning::VersionRejected)
    }
}
