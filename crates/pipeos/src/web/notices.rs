//! The notices on Home for what went wrong (#394): a job that failed, a
//! version that was rejected, and a disk with no room left. Each is read
//! from what the box keeps, and is there for as long as that says so.

use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use door::{Account, Job, Request, Response};

use super::Web;
use super::html::{esc, icon, is_owner, row};
use super::jobs::size;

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
        Some(row(&icon("no", "bad"), &name, &second, &end))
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
    row(&icon("no", "bad"), name, &second, end)
}

fn nearly_full(free: u64, whole: u64) -> bool {
    free < whole / 20
}

/// The bytes a program that is not root may still write to the file system
/// `folder` is on, and how many it has in all.
#[allow(unsafe_code)]
fn room(folder: &Path) -> Option<(u64, u64)> {
    let path = CString::new(folder.as_os_str().as_bytes()).ok()?;
    // SAFETY: the structure is numbers alone, so all zeros is one of it
    let mut found: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: the path ends in a zero byte, and `found` is ours to write
    if unsafe { libc::statvfs(path.as_ptr(), &raw mut found) } != 0 {
        return None;
    }
    let bytes = |blocks: u64| blocks.saturating_mul(found.f_frsize);
    Some((bytes(found.f_bavail), bytes(found.f_blocks)))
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
        row(&icon("no", "bad"), &name, &second, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disk_is_nearly_full_below_a_twentieth() {
        assert!(nearly_full(0, 100));
        assert!(nearly_full(4, 100));
        assert!(!nearly_full(5, 100));
    }
}
