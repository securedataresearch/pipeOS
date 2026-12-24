//! The notices on Home for what went wrong (#394): a job that failed, a
//! version that was rejected, and a disk with no room left; and for a job
//! that waits for a key (#386). Each is read from what the box keeps, and is
//! there for as long as that says so.

use std::path::Path;

use door::{Account, Job, Request, Response};

use super::Web;
use super::help::Warning;
use super::html::{esc, icon, is_owner, warning_row};
use super::jobs::size;
use crate::work::{nearly_full, room};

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
