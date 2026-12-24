//! Backing the box up to a USB drive, and bringing a new box back from one
//! (#243). `pipeosd` does both; these are the pages.

use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use door::{Account, BackupRun, BlankStick, Request, Response, Role, Secret, When};

use super::Web;
use super::boxes::TRUST_AGAIN;
use super::help::Warning;
use super::html::{alone, esc, field, group, icon, page_link, problem, row, warning_row};
use super::http::{Answer, Asked};
use super::jobs::size;
use super::pages::{code_field, form, hero, moment, small_form};
use crate::asks::NOT_AN_ANSWER;
use crate::boxes::Shown;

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

const TITLE: &str = "Bring a box back";

/// What the page shows about backups.
pub(super) struct Backups {
    ready: bool,
    pub(super) last: Option<BackupRun>,
    drives: Vec<BlankStick>,
    time: Option<When>,
}

/// The one time of day, and where it is. Until one is chosen the page puts
/// this device's own time zone in.
fn time_form(chosen: Option<&When>) -> String {
    let time = chosen.map_or("02:00".into(), |when| format!("{:02}:{:02}", when.hour, when.minute));
    let zone = chosen.map_or("UTC", |when| &when.zone);
    let fields = field("Time", "time", "time", &time, "")
        + &field(
            "Time zone",
            "zone",
            "text",
            zone,
            r#"spellcheck="false" maxlength="64""#,
        );
    let hint = if chosen.is_some() {
        "The box backs up every day at this time. If it is switched off then, it does so when it is on again."
    } else {
        "No time is chosen yet: the box backs up a day after the last backup."
    };
    let form = small_form(
        "/backup/time",
        &group("Time of the daily backup", &fields, hint),
        "Save",
    );
    if chosen.is_some() {
        form
    } else {
        form.replacen("<form ", "<form data-zone ", 1)
    }
}

/// What a backup says of the box it is of.
struct Backed {
    name: String,
    at: u64,
    id: String,
    others: bool,
    /// The accounts on it.
    people: Vec<Account>,
}

impl Web {
    /// What `pipeosd` says about backups.
    pub(super) fn backups(&self) -> Result<Backups, String> {
        match self.ask(&Request::Backup {})? {
            Response::Backup {
                ready,
                last,
                drives,
                time,
            } => Ok(Backups {
                ready,
                last,
                drives,
                time,
            }),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    pub(super) fn backup(&self, who: &Account, why: &str) -> Result<Answer, String> {
        self.backup_after(who, &problem(why, Warning::BackupRefused))
    }

    /// The page, under `above`.
    fn backup_after(&self, who: &Account, above: &str) -> Result<Answer, String> {
        let Backups {
            ready,
            last,
            drives,
            time,
        } = self.backups()?;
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
        let mut body = above.to_string() + &group("", &how, "");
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
            body += &time_form(time.as_ref());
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

    pub(super) fn set_backup_time(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let saved = match door::job_time(asked.typed("time")) {
            Some((hour, minute)) => self.ask(&Request::SetBackupTime {
                hour,
                minute,
                zone: asked.typed("zone").trim().into(),
            }),
            None => Err("that is not a time of day".into()),
        };
        match saved {
            Ok(_) => Ok(Answer::go_to("/backup")),
            Err(why) => self.backup_after(who, &problem(&why, Warning::BackupTimeRefused)),
        }
    }

    /// For a box nobody has claimed: instead of setting it up.
    pub(super) fn setup_back(&self, why: &str) -> Answer {
        let drives = self.backups().map(|found| found.drives).unwrap_or_default();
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
        let in_one = self.boxes.in_a_cluster();
        let intro = if in_one {
            "This box takes the place of the one the backup is of: its name, its people, its jobs and its files."
        } else {
            "This box becomes the one the backup is of: its name, its people, its jobs and its files."
        };
        let other = if in_one {
            r#"<p class="hint"><a href="/">Not now</a></p>"#
        } else {
            r#"<p class="hint"><a href="/setup">Set up a new box instead</a></p>"#
        };
        let body = hero(&icon("box", "big"), TITLE, intro) + &form("/setup/back", &inside, "Continue") + other;
        Answer::page(200, alone(TITLE, None, &body))
    }

    fn look_at_backup(&self, asked: &Asked) -> Result<Backed, String> {
        let request = Request::LookAtBackup {
            drive: asked.typed("drive").into(),
            code: Secret::new(asked.typed("code").into()),
        };
        match self.door.ask_within(&request, door::UPDATE_LIMIT)? {
            Response::Backed {
                name,
                at,
                id,
                others,
                people,
            } => Ok(Backed {
                name,
                at,
                id,
                others,
                people,
            }),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// What is typed first leads to a page that says what is lost, and that
    /// one, once the Owner says so, to the box being brought back.
    pub(super) fn bring_back(&self, asked: &Asked) -> Answer {
        let backed = match self.look_at_backup(asked) {
            Ok(backed) => backed,
            Err(why) => return self.setup_back(&why),
        };
        // the box the backup is of, and those that copied people to it, as
        // far as they are in this box's cluster
        let mut members = self.boxes.members();
        members.retain(|one| self.boxes.in_a_cluster() && !one.is_this);
        let old = members.iter().find(|one| one.id == backed.id).cloned();
        let from = |id: &str| backed.people.iter().any(|one| one.from.as_deref() == Some(id));
        let homes: Vec<Shown> = members
            .into_iter()
            .filter(|one| one.id != backed.id && from(&one.id))
            .collect();
        let silent = old.iter().chain(&homes).find(|one| !one.up);
        if let Some(silent) = silent.filter(|_| !self.boxes.has_listened()) {
            let why = format!("still looking for {}: try again in a moment", silent.name);
            return self.setup_back(&why);
        }
        let answers = old.as_ref().is_some_and(|old| old.up);
        // never taken out while it answers without its having been said
        let sure = asked.typed("sure") == "yes" && (!answers || asked.typed("answers") == "yes");
        if !sure {
            return self.before_bringing_back(asked, &backed, old.is_some(), answers, &homes);
        }
        let copies = match &old {
            Some(_) => self.boxes.copies_of(&backed.id, &homes),
            None => Vec::new(),
        };
        let request = Request::BringBack {
            drive: asked.typed("drive").into(),
            code: Secret::new(asked.typed("code").into()),
            copies,
        };
        match self.door.ask_within(&request, door::UPDATE_LIMIT) {
            Ok(Response::BroughtBack { name, left_out, kept }) => {
                if old.is_some() {
                    self.boxes.replaced(&backed.id, &backed.name);
                }
                let then = after(&left_out, &kept);
                let body = hero(&icon("box", "big"), &format!("{name} is back"), &esc(&then));
                Answer::page(200, alone(TITLE, None, &format!("<div data-restarts>{body}</div>")))
            }
            Ok(_) => self.setup_back(NOT_AN_ANSWER),
            Err(why) => self.setup_back(&why),
        }
    }

    fn before_bringing_back(
        &self,
        asked: &Asked,
        backed: &Backed,
        listed: bool,
        answers: bool,
        homes: &[Shown],
    ) -> Answer {
        let Backed {
            name,
            at,
            id,
            others,
            people,
        } = backed;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let made = format!(
            "The backup was made on {}, {}.",
            moment(*at),
            ago(now.saturating_sub(*at))
        );
        let heard = if listed { self.boxes.last_heard(id) } else { None };
        let (lost, when) = match heard.filter(|heard| heard > at) {
            Some(heard) => (
                format!(
                    "What was made on {name} from {} until {} is lost",
                    moment(*at),
                    moment(heard)
                ),
                format!("The other boxes last heard {name} then."),
            ),
            None => (
                format!("Everything made on {name} since then is lost"),
                "Files, results, jobs, people and keys that were added or changed after the backup are not in it."
                    .into(),
            ),
        };
        let mut rows = row(&icon("no", "bad"), &lost, &when, "");
        rows += &row(
            &icon("clock", ""),
            "Its jobs run at their next times",
            "None is run now to make up for a time that was missed",
            "",
        );
        if listed {
            rows += &row(
                &icon("boxes", ""),
                &format!("{name} is taken out of the cluster"),
                &format!("This box takes its name. {TRUST_AGAIN}"),
                "",
            );
        }
        let mut warnings = String::new();
        // who does not come with it, as pipeosd goes about it
        if *others || self.boxes.in_a_cluster() {
            let hand_over = if listed && !answers {
                self.boxes.would_hand_over(id, homes)
            } else {
                Vec::new()
            };
            let handed = |one: &Account| one.from.as_ref().is_some_and(|from| hand_over.contains(from));
            let an_owner = people
                .iter()
                .any(|one| one.role == Role::Owner && (one.from.is_none() || handed(one)));
            let (mut stay, mut left, mut why) = (Vec::new(), Vec::new(), BTreeSet::new());
            for one in people.iter().filter(|one| one.from.is_some() && !handed(one)) {
                if !an_owner && one.role == Role::Owner {
                    stay.push(one.name.as_str());
                    continue;
                }
                left.push(one.name.as_str());
                let home = homes.iter().find(|home| Some(&home.id) == one.from.as_ref());
                why.insert(match home {
                    _ if !self.boxes.in_a_cluster() => "This box is not in the cluster.".into(),
                    _ if !listed => format!("{name} is not in the cluster any more."),
                    _ if answers => {
                        format!("They are handed over only for a box that does not answer. Switch {name} off first.")
                    }
                    None => "The box they came from is not in the cluster any more.".into(),
                    Some(home) if !home.up => format!("{} must be switched on. Switch it on first.", home.name),
                    Some(home) => format!(
                        "{} is not ready to hand them over: it may only just have lost {name}. Cancel, wait a \
                         minute, and try again.",
                        home.name
                    ),
                });
            }
            if !stay.is_empty() {
                let title = format!("{} stays an Owner, as in the backup", stay.join(", "));
                let text = "No other Owner can be brought back, and this box needs one. The password is the one \
                            from when the backup was made.";
                warnings += &group("", &row(&icon("no", "warn"), &esc(&title), text, ""), "");
            }
            if !left.is_empty() {
                let title = format!("These people are not brought back: {}", left.join(", "));
                let why: Vec<String> = why.into_iter().collect();
                let text = format!(
                    "{} Or go on, and copy them to this box afterwards on the Users page of the box they came from.",
                    why.join(" ")
                );
                warnings += &group("", &row(&icon("no", "warn"), &esc(&title), &esc(&text), ""), "");
            }
        }
        if answers {
            warnings += &group(
                &format!("{name} still answers"),
                &format!(
                    r#"<li><label class="row"><input type="checkbox" name="answers" value="yes" required><span class="text"><b>Take {} out although it is switched on</b></span></label></li>"#,
                    esc(name)
                ),
                "Is this the right drive? A box that works needs no other to take its place.",
            );
        }
        if *others && !self.boxes.in_a_cluster() {
            let text = format!(
                "To take its place there, first accept this box on another box's Cluster page, and then do this \
                 again. If you go on now, this box stays by itself and {name} stays in the list of the others."
            );
            let row = row(&icon("no", "warn"), &format!("{name} was in a cluster"), &text, "");
            warnings += &group("", &row, "");
        }
        let hidden = format!(
            r#"<input type="hidden" name="drive" value="{}"><input type="hidden" name="code" value="{}"><input type="hidden" name="sure" value="yes">"#,
            esc(asked.typed("drive")),
            esc(asked.typed("code"))
        );
        let body = hero(&icon("box", "big"), &format!("Bring back {name}?"), &made)
            + &form(
                "/setup/back",
                &(hidden + &group("", &rows, "") + &warnings),
                "Bring it back",
            )
            + r#"<p class="hint"><a href="/setup/back">Cancel</a></p>"#;
        Answer::page(200, alone(TITLE, None, &body))
    }
}

/// What the last page says: who can sign in, and who cannot.
fn after(left_out: &[String], kept: &[String]) -> String {
    let mut then = String::from("The box restarts now.");
    if !kept.is_empty() {
        then += &format!(
            " {} is an Owner here, with the password from when the backup was made.",
            kept.join(" and ")
        );
    }
    if left_out.is_empty() {
        then += " Then sign in as you did before.";
    } else {
        then += &format!(
            " These people were not brought back: {}. Copy them to this box again on the Users page of the box \
             they came from. Everybody else signs in as before.",
            left_out.join(", ")
        );
    }
    then
}

/// How long ago, in days.
fn ago(seconds: u64) -> String {
    match seconds / 86_400 {
        0 => "less than a day ago".into(),
        1 => "1 day ago".into(),
        days => format!("{days} days ago"),
    }
}
