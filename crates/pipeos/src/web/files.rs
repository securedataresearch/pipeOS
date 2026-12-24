//! The office's files (#521): what people put on the box for jobs to read.
//!
//! ```text
//! files/   the dashboard's; every job may read it and none may change it
//! bin/     the dashboard's alone: what was deleted, as STAMP-NAME, the
//!          second it was deleted before its name
//! ```
//!
//! This is the one place where the dashboard changes something on the box
//! by itself: a file can be larger than anything `pipeosd` is asked. One
//! flat list for now, with no folders in it.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use door::{Account, OFFICE_FILES, Role};

use super::Web;
use super::help::Warning;
use super::html::{esc, group, icon, page_link, problem, row, warning_row};
use super::http::{Answer, Asked};
use super::jobs::{a_file, encoded, size};
use super::pages::moment;
use crate::boxes::{Shown, Theirs};
use crate::work::Named;

/// The largest file a person puts here.
const LARGEST: usize = 32 * 1024 * 1024;

/// The most a browser may send with one: the file, and what a form puts
/// around it.
pub const MOST_SENT: usize = LARGEST + 4096;

/// How long what was deleted can be put back.
const KEPT: u64 = 30 * 24 * 60 * 60;

/// A file here or in the bin.
struct Kept {
    /// What it is called on the disk.
    on_disk: String,
    /// What people call it.
    name: String,
    bytes: u64,
    /// When it was changed, or for the bin when it was deleted.
    when: u64,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// A name a file may have here: one that is a file's name and nothing more.
fn proper(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 170
        && !name.starts_with('.')
        && !name.contains(|c: char| c == '/' || c == '\\' || c.is_control())
}

/// The files of a folder, by name. `bin`: each is named with when it was
/// deleted.
fn kept(dir: &Path, bin: bool) -> Vec<Kept> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut all: Vec<Kept> = entries
        .flatten()
        .filter_map(|entry| {
            let on_disk = entry.file_name().into_string().ok()?;
            let about = fs::symlink_metadata(entry.path()).ok()?;
            let (when, name) = if bin {
                let (stamp, name) = on_disk.split_once('-')?;
                (stamp.parse().ok()?, name.to_string())
            } else {
                (u64::try_from(about.mtime()).unwrap_or(0), on_disk.clone())
            };
            (about.is_file() && proper(&name)).then_some(Kept {
                on_disk,
                name,
                bytes: about.len(),
                when,
            })
        })
        .collect();
    all.sort_by(|a, b| (&a.name, b.when).cmp(&(&b.name, a.when)));
    all
}

/// Takes out of the bin what has been there for 30 days.
fn empty(bin: &Path, now: u64) {
    for old in kept(bin, true).iter().filter(|one| one.when + KEPT < now) {
        let _ = fs::remove_file(bin.join(&old.on_disk));
    }
}

/// Into the bin, under the second it went.
fn delete(files: &Path, bin: &Path, name: &str) -> Result<(), String> {
    fs::rename(files.join(name), bin.join(format!("{}-{name}", now())))
        .map_err(|e| format!("{name} was not deleted: {e}"))
}

impl Web {
    /// Where the office's files are, and the bin.
    fn places(&self) -> Result<(PathBuf, PathBuf), String> {
        let (_, results) = self.the_jobs()?;
        let data = results.parent().ok_or("the box has no place for files")?;
        Ok((data.join("files"), data.join("bin")))
    }

    /// The names of the office's files.
    pub(super) fn office_files(&self) -> Result<Vec<String>, String> {
        let (files, _) = self.places()?;
        Ok(kept(&files, false).into_iter().map(|one| one.name).collect())
    }

    pub(super) fn files(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let mut body = problem(why, Warning::FileRefused);
        if who.role != Role::Viewer {
            let (files, bin) = self.places()?;
            empty(&bin, now());
            let press = |to: &str, field: &str, value: &str, more: &str, button: &str| {
                format!(
                    r#"<form method="post" action="{to}"{more}><input type="hidden" name="{field}" value="{}"><button class="btn">{button}</button></form>"#,
                    esc(value)
                )
            };
            let mut rows: String = kept(&files, false)
                .iter()
                .map(|one| {
                    let open = format!(
                        r#"<a class="btn" href="/files/one?name={}">Open</a>"#,
                        encoded(&one.name)
                    );
                    let sure = format!(
                        r#" data-sure="Delete {}?" data-lost="It stays in the bin for 30 days.""#,
                        esc(&one.name)
                    );
                    let end = open + &press("/files/delete", "name", &one.name, &sure, "Delete");
                    let second = format!("{}, changed {}", size(one.bytes), moment(one.when));
                    row(&icon("file", ""), &one.name, &second, &end)
                })
                .collect();
            if rows.is_empty() {
                rows = row(&icon("file", ""), "Nothing yet", "", "");
            }
            rows += r#"<li><form class="row" method="post" action="/files/put" enctype="multipart/form-data"><span class="text"><input type="file" name="file" required aria-label="A file from this device"></span><button class="btn main">Add</button></form></li>"#;
            body += &group(
                "Office files",
                &rows,
                "Jobs can read these and cannot change them. A file is at most 32 MB.",
            );
            let binned: String = kept(&bin, true)
                .iter()
                .map(|one| {
                    let end = press("/files/back", "was", &one.on_disk, "", "Put back");
                    let second = format!("{}, deleted {}", size(one.bytes), moment(one.when));
                    row(&icon("file", ""), &one.name, &second, &end)
                })
                .collect();
            if !binned.is_empty() {
                body += &group("Bin", &binned, "What is deleted stays here for 30 days.");
            }
        }
        // the box that holds the name lists what the others have too
        if self.boxes.members().iter().any(|one| one.is_this && one.has_name) {
            for (one, files) in self.boxes.files_elsewhere(who) {
                body += &elsewhere(&one, files);
            }
        }
        body += &group(
            "From jobs",
            &page_link(&icon("file", ""), "Results", "/results"),
            "What jobs made, once it is approved.",
        );
        Ok(Answer::page(200, self.page(who, "/files", "Files", &body)))
    }

    /// One office file, to look at or keep.
    pub(super) fn one_file(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let Some(holding) = self.may_send(who) else {
            return Ok(super::pages::sorry(
                429,
                "Many files are being fetched. Try again in a moment.",
            ));
        };
        let (files, _) = self.places()?;
        // only what is in the list: nothing that was typed becomes a path
        let Some(one) = kept(&files, false)
            .into_iter()
            .find(|one| one.name == asked.typed("name"))
        else {
            return self.files(who, "that file is not there any more");
        };
        let body = fs::read(files.join(&one.name)).map_err(|e| format!("{}: {e}", one.name))?;
        let [all, mine] = holding;
        Ok(a_file(&one.name, body).holding(all).holding(mine))
    }

    /// A file somebody sent. One of the same name goes to the bin.
    pub(super) fn put_file(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let Some((name, body)) = &asked.sent else {
            return self.files(who, "choose a file first");
        };
        let (files, bin) = self.places()?;
        let refused = if !proper(name) {
            Some(format!("a file cannot be called {name}"))
        } else if body.len() > LARGEST {
            Some("a file is at most 32 MB".into())
        } else if kept(&files, false).len() + kept(&bin, true).len() >= OFFICE_FILES {
            Some(format!("{OFFICE_FILES} files are here already, with the bin"))
        } else {
            None
        };
        if let Some(why) = refused {
            return self.files(who, &why);
        }
        // beside, and renamed when it is whole: a job never reads half
        let making = files.join(format!(".new-{name}"));
        let write = || {
            let _ = fs::remove_file(&making);
            let mut file = OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o644)
                .open(&making)?;
            file.write_all(body)?;
            file.sync_all()
        };
        let done = write().map_err(|e| format!("{name} was not kept: {e}")).and_then(|()| {
            if files.join(name).exists() {
                delete(&files, &bin, name)?;
            }
            fs::rename(&making, files.join(name)).map_err(|e| format!("{name} was not kept: {e}"))
        });
        match done {
            Ok(()) => Ok(Answer::go_to("/files")),
            Err(why) => {
                let _ = fs::remove_file(&making);
                self.files(who, &why)
            }
        }
    }

    pub(super) fn delete_file(&self, who: &Account, name: &str) -> Result<Answer, String> {
        let (files, bin) = self.places()?;
        if !kept(&files, false).iter().any(|one| one.name == name) {
            return self.files(who, "that file is not there any more");
        }
        match delete(&files, &bin, name) {
            Ok(()) => Ok(Answer::go_to("/files")),
            Err(why) => self.files(who, &why),
        }
    }

    /// Out of the bin, as it was.
    pub(super) fn file_back(&self, who: &Account, was: &str) -> Result<Answer, String> {
        let (files, bin) = self.places()?;
        let Some(one) = kept(&bin, true).into_iter().find(|one| one.on_disk == was) else {
            return self.files(who, "that file is not in the bin any more");
        };
        if files.join(&one.name).exists() {
            let why = format!("there is a newer {} now. Delete that one first", one.name);
            return self.files(who, &why);
        }
        match fs::rename(bin.join(&one.on_disk), files.join(&one.name)) {
            Ok(()) => Ok(Answer::go_to("/files")),
            Err(e) => self.files(who, &format!("{} was not put back: {e}", one.name)),
        }
    }
}

/// The files of another box, by name and size. Each leads to the box that
/// has it: nothing of what is in one is here.
fn elsewhere(one: &Shown, files: Theirs<Vec<Named>>) -> String {
    let name = &one.name;
    let nothing = |what: &str| row(&icon("box", ""), what, "", "");
    let rows = match files {
        Theirs::Shown(files) if files.is_empty() => nothing("No files there"),
        Theirs::Shown(files) => files
            .iter()
            .map(|file| {
                let open = format!(
                    r#"<a class="btn" href="https://{}.local/files/one?name={}">Open</a>"#,
                    esc(name),
                    encoded(&file.name)
                );
                row(&icon("file", ""), &file.name, &size(file.bytes), &open)
            })
            .collect(),
        Theirs::NoAccount => nothing("You have no account there"),
        Theirs::Closed => nothing("Your role there does not open its files"),
        Theirs::Silent if one.up => nothing("It did not say which files it has"),
        Theirs::Silent => warning_row(&icon("box", ""), "It is not answering", "", "", Warning::BoxSilent),
    };
    group(&format!("Files on {name}"), &rows, "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_a_files_name_and_nothing_more() {
        for name in ["May hours.csv", "Zoë's list (2).xlsx"] {
            assert!(proper(name), "{name}");
        }
        for name in ["", ".hidden", "..", "a/b", "a\\b", "a\nb"] {
            assert!(!proper(name), "{name:?}");
        }
    }

    #[test]
    fn the_bin_keeps_a_file_for_thirty_days() {
        let dir = std::env::temp_dir().join(format!("pipeos-bin-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let day = 24 * 60 * 60;
        fs::write(dir.join(format!("{}-old.txt", 100 * day)), "old").unwrap();
        fs::write(dir.join(format!("{}-new.txt", 102 * day)), "new").unwrap();
        empty(&dir, 131 * day);
        let left: Vec<String> = kept(&dir, true).into_iter().map(|one| one.name).collect();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, ["new.txt"]);
    }
}
