//! Backing the box up to a USB drive, and bringing a new box back from one
//! (#243). `pipeosd` does both; these are the pages.

use door::{Account, BackupRun, BlankStick, Request, Response, Secret};

use super::Web;
use super::help::Warning;
use super::html::{alone, esc, group, icon, page_link, problem, row, warning_row};
use super::http::{Answer, Asked};
use super::jobs::size;
use super::pages::{code_field, form, hero, moment};
use crate::asks::NOT_AN_ANSWER;

/// What a drive is called for people.
fn called(drive: &BlankStick) -> String {
    let what = if drive.what.is_empty() {
        "USB drive"
    } else {
        &drive.what
    };
    format!("{what}, {}", size(drive.size))
}

const NO_DRIVE: &str = "Plug in a USB drive of 8 GB or more, and open this page again";

impl Web {
    /// What `pipeosd` says about backups.
    pub(super) fn backups(&self) -> Result<(bool, Option<BackupRun>, Vec<BlankStick>), String> {
        match self.ask(&Request::Backup {})? {
            Response::Backup { ready, last, drives } => Ok((ready, last, drives)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    pub(super) fn backup(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let (ready, last, drives) = self.backups()?;
        let how = match &last {
            None => warning_row(
                &icon("no", "bad"),
                "This box has never been backed up",
                "",
                "",
                Warning::NeverBackedUp,
            ),
            Some(BackupRun { at, problem: None, .. }) => {
                row(&icon("yes", "ok"), "The last backup worked", &moment(*at), "")
            }
            Some(BackupRun {
                at,
                problem: Some(why),
                good,
            }) => {
                let good = match good {
                    Some(good) => format!(". The last that worked: {}", moment(*good)),
                    None => String::new(),
                };
                warning_row(
                    &icon("no", "bad"),
                    "The last backup did not work",
                    &format!("{}: {why}{good}", moment(*at)),
                    "",
                    Warning::BackupFailed,
                )
            }
        };
        let mut body = problem(why, Warning::BackupRefused) + &group("", &how, "");
        if ready {
            let mut rows: String = drives
                .iter()
                .map(|drive| {
                    let press = format!(
                        r#"<form method="post" action="/backup/now" data-sure="Back up to this drive?" data-lost="Anything on it that is not a backup of this box is erased."><input type="hidden" name="drive" value="{}"><button class="btn main">Back up now</button></form>"#,
                        esc(&drive.id)
                    );
                    row(&icon("down", ""), &called(drive), "", &press)
                })
                .collect();
            if rows.is_empty() {
                rows = row(&icon("down", ""), "No drive is plugged in", NO_DRIVE, "");
            }
            body += &group(
                "Back up to a USB drive",
                &rows,
                "The drive is used for backups only and keeps the last two. Leave it plugged in: after the first backup the box makes one every day by itself. A new box is brought back from it with the recovery code.",
            );
        } else {
            body += &group(
                "Before the first backup",
                &page_link(&icon("key", ""), "Make a new recovery code", "/users"),
                "A backup is opened with the recovery code, and this box got its code before it could make backups. Make a new code on the Users page and write it down.",
            );
        }
        Ok(Answer::page(200, self.page(who, "/backup", "Backup", &body)))
    }

    pub(super) fn back_up(&self, who: &Account, drive: &str) -> Result<Answer, String> {
        let drive = drive.to_string();
        match self.door.ask_within(&Request::BackUp { drive }, door::UPDATE_LIMIT) {
            Ok(_) => Ok(Answer::go_to("/backup")),
            Err(why) => self.backup(who, &why),
        }
    }

    /// For a box nobody has claimed: instead of setting it up.
    pub(super) fn setup_back(&self, why: &str) -> Answer {
        let drives = self.backups().map(|found| found.2).unwrap_or_default();
        let mut rows: String = drives
            .iter()
            .enumerate()
            .map(|(i, drive)| {
                format!(
                    r#"<li><label class="row"><input type="radio" name="drive" value="{}" required{}><span class="text"><b>{}</b></span></label></li>"#,
                    esc(&drive.id),
                    if i == 0 { " checked" } else { "" },
                    esc(&called(drive))
                )
            })
            .collect();
        if rows.is_empty() {
            rows = row(&icon("down", ""), "No drive is plugged in", NO_DRIVE, "");
        }
        let code = code_field("required");
        let inside = problem(why, Warning::BringBackRefused)
            + &group("The drive with the backup", &rows, "")
            + &group(
                "",
                &code,
                "The words that were kept on paper for the box the backup is of, in their order.",
            );
        let body = hero(
            &icon("box", "big"),
            "Bring a box back",
            "This box becomes the one the backup is of: its name, its people, its jobs and its files.",
        ) + &form("/setup/back", &inside, "Bring it back")
            + r#"<p class="hint"><a href="/setup">Set up a new box instead</a></p>"#;
        Answer::page(200, alone("Bring a box back", None, &body))
    }

    pub(super) fn bring_back(&self, asked: &Asked) -> Answer {
        let request = Request::BringBack {
            drive: asked.typed("drive").into(),
            code: Secret::new(asked.typed("code").into()),
        };
        match self.door.ask_within(&request, door::UPDATE_LIMIT) {
            Ok(Response::BroughtBack { name }) => {
                let body = hero(
                    &icon("box", "big"),
                    &format!("{name} is back"),
                    "The box restarts now. Then sign in as you did before.",
                );
                Answer::page(
                    200,
                    alone("Bring a box back", None, &format!("<div data-restarts>{body}</div>")),
                )
            }
            Ok(_) => self.setup_back(NOT_AN_ANSWER),
            Err(why) => self.setup_back(&why),
        }
    }
}
