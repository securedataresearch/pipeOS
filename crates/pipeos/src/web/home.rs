//! The first page of someone signed in.

use door::{Account, Request, Response};

use super::help::Warning;
use super::html::{
    Look, button, choice, entry, field, form, group, hidden, icon, input, is_owner, lines_field, link_button, picture,
    press, problem, row, verdict, warning_row,
};
use super::http::Answer;
use super::pages::moment;
use super::{Accounts, Web, notices};

impl Web {
    /// On the coordinator's box: the one field a person hands the team its
    /// work in, and what was asked before.
    fn team(&self, who: &Account) -> String {
        let Ok(Response::Team {
            role: Some(cluster::Role::Coordinator),
            asked,
        }) = self.ask(&Request::Team {})
        else {
            return String::new();
        };
        let before: String = asked
            .iter()
            .take(5)
            .map(|one| {
                let mut second = format!("{}, for {}", one.by, one.repository);
                if !one.branch.is_empty() {
                    second += &format!(", branch {}", one.branch);
                }
                if one.person_merges {
                    second += ", a person merges";
                }
                second += &format!(", on {}", moment(one.at));
                row(&icon("yes", "ok"), &one.text, &second, "")
            })
            .collect();
        let mut body = String::new();
        if is_owner(who) {
            let last = asked.first().map_or("", |one| one.repository.as_str());
            let branch = asked.first().map_or("", |one| one.branch.as_str());
            let person = if asked.first().is_some_and(|one| one.person_merges) {
                "checked"
            } else {
                ""
            };
            let plain = r#"autocapitalize="none" autocomplete="off" spellcheck="false""#;
            let fields = lines_field(
                "What should the team build?",
                "text",
                r#"rows="3" required maxlength="4000""#,
                "",
            ) + &field(
                "Repository at GitHub",
                "repository",
                "text",
                last,
                &format!(r#"placeholder="owner/name" {plain}"#),
            ) + &entry(
                "Branch, if not the main one",
                &input("text", "branch", branch, &format!(r#"maxlength="100" {plain}"#)),
            ) + &choice(
                "checkbox",
                "person",
                person,
                "A person merges",
                "The tester says when a piece passed and merges nothing. The team goes on once somebody merged it at GitHub.",
            );
            let hint = "Say it as you would to a colleague. This box splits it into pieces of work, and the other boxes write, test and run them. You can read along on the board.";
            body += &form(
                "/team/ask",
                &group("Ask the team", &fields, hint),
                "Hand it to the team",
            );
        }
        if !before.is_empty() {
            body += &group("Asked before", &before, "");
        }
        body
    }

    pub(super) fn home(&self, who: &Account, accounts: &Accounts, why: &str) -> Answer {
        // why is said to an Owner only: it can name files and disks
        let well = self.health().map_err(|why| {
            if is_owner(who) {
                why
            } else {
                "An Owner of this box can see why".into()
            }
        });
        let mut needs = String::new();
        let mut checks = match &well {
            Ok(()) => row(&icon("yes", "ok"), "Health", "Every check passed", ""),
            Err(why) => warning_row(&icon("no", "bad"), "Health", why, "", Warning::BoxNeedsYou),
        };
        if let Ok(Response::Clock { now, wrong, .. }) = self.ask(&Request::Clock {}) {
            let time = moment(now);
            match wrong {
                None => checks += &row(&icon("yes", "ok"), "Clock", &time, ""),
                Some(why) => {
                    let end = link_button(Look::Soft, "/updates", "Set it");
                    let end = if is_owner(who) { end.as_str() } else { "" };
                    needs += &warning_row(
                        &icon("clock", ""),
                        "The clock is wrong",
                        &format!("{time}: {why}"),
                        end,
                        Warning::ClockWrong,
                    );
                }
            }
        }
        checks += &row(&icon("yes", "ok"), "Version", &release::Version::built_as_text(), "");
        let (needed, volume) = self.volume_rows(who);
        needs += &needed;
        checks += &volume;
        if is_owner(who)
            && let Some(last) = accounts.recovered.last()
        {
            needs += &warning_row(
                &icon("key", ""),
                "The recovery code was used",
                &format!("Last on {}", moment(*last)),
                &link_button(Look::Soft, "/users", "See users"),
                Warning::CodeUsed,
            );
        }
        if is_owner(who) && !accounts.code_kept {
            needs += &warning_row(
                &icon("key", ""),
                "Nobody has confirmed the recovery code",
                "This is still open. A code is never shown twice: make a new one, and write it down",
                &press(
                    "/users/recovery-code",
                    "",
                    &hidden("then", "home"),
                    &button(Look::Soft, "Make a new code"),
                ),
                Warning::CodeNotConfirmed,
            );
        }
        let mut no_backup = false;
        if let Ok(Some(door::BackupRun {
            at, problem: Some(why), ..
        })) = self.backups().map(|found| found.last)
        {
            no_backup = true;
            let end = if is_owner(who) {
                link_button(Look::Soft, "/backup", "See backup")
            } else {
                String::new()
            };
            needs += &warning_row(
                &icon("down", ""),
                "The last backup did not work",
                &format!("{}: {why}", moment(at)),
                &end,
                Warning::BackupFailed,
            );
        }
        let jobs = self.the_jobs();
        if is_owner(who)
            && let Ok((jobs, _)) = &jobs
        {
            needs += &self.asks_of(jobs, "/");
            needs += &notices::waiting_jobs(jobs);
        }
        if is_owner(who) {
            needs += &self.waiting_requests();
            needs += &self.waiting_devices();
        }
        if let Ok((jobs, results)) = &jobs {
            needs += &notices::failed_jobs(who, jobs);
            needs += &notices::full_disk(who, results);
        }
        needs += &self.rejected_update(who);
        if is_owner(who)
            && let Ok(taken) = self.boxes.taken_out()
        {
            for gone in taken {
                needs += &warning_row(
                    &icon("key", ""),
                    &format!("{} was taken out", gone.name),
                    "See which accounts and keys it had, and say when that is seen to",
                    &link_button(Look::Soft, "/cluster/removed", "See them"),
                    Warning::BoxTakenOut,
                );
            }
        }
        needs += &self.taken_out(who);
        if self.boxes.has_listened() {
            for gone in self.boxes.members().iter().filter(|one| !one.up) {
                needs += &warning_row(
                    &icon("boxes", ""),
                    &format!("{} is not answering", gone.name),
                    "Is it switched on, and is its cable in?",
                    &link_button(Look::Soft, "/cluster", "See the cluster"),
                    Warning::BoxSilent,
                );
            }
        }
        let (title, text) = match &well {
            Ok(()) if needs.is_empty() => ("This box is working", "Nothing needs you."),
            Ok(()) if no_backup => ("Backup failed", "Jobs keep running."),
            Ok(()) => ("This box is working", ""),
            Err(why) => ("This box needs you", why.as_str()),
        };
        let mut body = problem(why, Warning::Refused)
            + &verdict(&picture(well.is_ok() && !no_backup), title, text)
            + &self.answered(who)
            + &self.team(who);
        if !needs.is_empty() {
            body += &group("Needs you", &needs, "");
        }
        body += &self.since_seen(who);
        if is_owner(who) && !self.boxes.in_a_cluster() {
            body += &self.live(who);
        }
        body += &group("Checks", &checks, "");
        if is_owner(who) {
            body += &self.never_backed_up("Backup");
        }
        if is_owner(who) && !self.boxes.in_a_cluster() {
            body += &self.start_others();
            body += &self.pass_form();
            body += &self.power_form();
        }
        body += &Self::all_notices_link();
        Answer::page(200, self.page(who, "/", "Home", &body))
    }

    /// On a box that was taken out of its cluster, such as one that died and
    /// was switched on again after another took its place (#433).
    fn taken_out(&self, who: &Account) -> String {
        let Ok(Response::Cluster { left: true, .. }) = self.ask(&Request::Cluster {}) else {
            return String::new();
        };
        let end = if is_owner(who) {
            press("/cluster/left", "", "", &button(Look::Soft, "Understood"))
        } else {
            String::new()
        };
        warning_row(
            &icon("boxes", "bad"),
            "This box was taken out of its cluster",
            "It is by itself now. If another box was restored from its backup, switch this one off: both would run the same jobs.",
            &end,
            Warning::WasTakenOut,
        )
    }
}
