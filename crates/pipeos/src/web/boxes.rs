//! The pages about other boxes: the ones that wait to be accepted, and the
//! ones in this box's cluster (`docs/cluster.md`).

use std::time::Duration;

use door::{Account, HeardJobs, Request, Response};

use super::Web;
use super::help::{self, Warning};
use super::html::{
    self, Look, alone, button, buttons, choice, choosing_button, copy_line, field, first_in_form, form, form_of, group,
    hero, hidden, icon, is_owner, link_button, option, page_link, press, problem, row, select, small_form, status,
    verdict, warning_row,
};
use super::http::{Answer, Asked};
use super::pages::{moment, not_now};
use crate::boxes::{Measured, SHORT, STANDARD, Share, Shown, Theirs};
use crate::work::{Work, same_person};

impl Web {
    /// The boxes, as they are this moment. The page asks for it again every
    /// few seconds.
    pub(super) fn live(&self, who: &Account) -> String {
        html::live("/cluster/now", &self.cluster_now(who))
    }

    pub(super) fn cluster_now(&self, who: &Account) -> String {
        let mut now = String::new();
        if self.boxes.in_a_cluster() {
            let members = self.boxes.members();
            now += &as_a_whole(&members, self.boxes.has_listened());
            // one that answers and has nobody on it can have a box restored
            let empty = |one: &Shown| {
                let heard = self.boxes.jobs_of(&one.id);
                is_owner(who)
                    && !one.is_this
                    && heard.is_some_and(|heard| heard.owners.is_empty() && heard.jobs.is_empty())
            };
            let rows: String = members.iter().map(|one| member(one, empty(one))).collect();
            let hint = if members.iter().all(|one| one.up) {
                "Each keeps its own people, jobs and files."
            } else {
                "If a box that does not answer has its disk in another machine now, that machine is locked until it is \
                 given the box’s recovery code. Plug a screen into it: it says where to type the code."
            };
            now += &group("Boxes", &rows, hint);
            // jobs are an Owner's to see: an Owner on the box they are of,
            // as it last said
            if self.boxes.has_listened() {
                let person = self.boxes.person(who);
                for one in members.iter().filter(|one| !one.up) {
                    let heard = self.boxes.jobs_of(&one.id);
                    let theirs = match &heard {
                        Some(heard) => heard.owners.iter().any(|owner| same_person(owner, &person)),
                        // it never said, so there is nothing of it to see
                        None => is_owner(who),
                    };
                    if theirs {
                        now += &not_running(&one.name, heard.as_ref());
                    }
                }
            }
            now += &self.count();
            if is_owner(who) {
                now += &self.count_form();
            }
        }
        if is_owner(who) {
            now += &self.waiting();
        }
        now
    }

    /// The new boxes, all chosen already, and one button.
    fn waiting(&self) -> String {
        let (blank, waiting): (Vec<_>, Vec<_>) = self.boxes.waiting().into_iter().partition(|one| one.no_disk);
        // a machine with no disk is accepted by itself, at every start: one
        // press for one machine (#715)
        let blank: String = blank
            .iter()
            .map(|one| {
                let second = format!("No disk. Box {}, check {}", &one.id[..4], six(one.digits));
                let rows = row(&icon("box", ""), &one.model, &second, "");
                let hint = "It was started from a box of this cluster and keeps nothing when it stops. The same six \
                            digits are on its own screen: compare them before you accept it.";
                form(
                    "/cluster/accept",
                    &(group("A machine with no disk is waiting", &rows, hint) + &hidden(&one.id, "on")),
                    "Accept this machine",
                )
            })
            .collect();
        if waiting.is_empty() {
            return blank;
        }
        let rows: String = waiting
            .iter()
            .map(|one| {
                let second = format!("Box {}, check {}", &one.id[..4], six(one.digits));
                choice("checkbox", &one.id, "checked", &one.model, &second)
            })
            .collect();
        let (title, accept) = match waiting.len() {
            1 => ("A new box is waiting", "Accept it"),
            _ => ("New boxes are waiting", "Accept them"),
        };
        let hint = "The same six digits are on the new box’s own screen. If you do not compare them, somebody on your \
                    network could pass another machine off as yours.";
        blank + &form("/cluster/accept", &group(title, &rows, hint), accept)
    }

    /// The measurement that runs, or the last result.
    fn count(&self) -> String {
        let (now, before) = self.boxes.count_now();
        if let Some(now) = now {
            let what = if now.together {
                "Every box together"
            } else {
                "This box alone, to have a time to compare with"
            };
            let second = format!(
                "{} percent, {} seconds",
                (now.progress * 100.0).floor(),
                now.took.as_secs()
            );
            let rows = row(&icon("boxes", ""), what, &second, "") + &strip(&now.shares, &now.pieces);
            let hint = format!(
                "The record gaps between the primes below {}. Each box takes the next piece when it has finished one.",
                words(now.limit)
            );
            return group(crate::measure::HEADING, &rows, &hint);
        }
        before.first().map_or_else(String::new, measured)
    }

    /// The button that starts a measurement, or stops it.
    fn count_form(&self) -> String {
        if self.boxes.count_now().0.is_some() {
            return small_form("/cluster/count/stop", "", "Stop");
        }
        let hint = format!(
            "The same sum each time: the record gaps between the primes below {}, on this box alone and then on \
             every box. The answer is known, so it is checked. It says how well the boxes share out plain \
             computing, and nothing about the network or the storage.",
            words(STANDARD)
        );
        let tries = choosing_button(Look::Soft, "below", &STANDARD.to_string(), "Measure")
            + " "
            + &choosing_button(Look::Soft, "below", &SHORT.to_string(), "A short try");
        let inside = group("Measure", "", &hint) + &buttons(&tries);
        form_of("/cluster/count", "", &inside)
    }

    pub(super) fn cluster(&self, who: &Account, why: &str) -> Answer {
        // a box by itself has no such page: its first page has the new boxes
        // that wait, and says what went wrong with accepting them
        if !self.boxes.in_a_cluster() {
            if why.is_empty() {
                return Answer::go_to("/");
            }
            return match self.accounts() {
                Ok(accounts) => self.home(who, &accounts, why),
                Err(why) => not_now(&why),
            };
        }
        // the list is asked for when the page is opened, and not every few
        // seconds with the boxes
        let mut body = problem(why, Warning::ClusterRefused) + &self.live(who) + &one_list(&self.boxes.work(who));
        let others: Vec<Shown> = self.boxes.members().into_iter().filter(|one| !one.is_this).collect();
        if is_owner(who) && !others.is_empty() {
            // the boxes that do work: a program on a computer has no role
            let all: Vec<Shown> = self.boxes.members().into_iter().filter(|one| !one.no_work).collect();
            let held: Vec<cluster::Role> = all.iter().filter_map(|one| one.role).collect();
            // three that are a team become four when a fourth has joined
            let a_team = cluster::Role::are_a_team(&held) && (all.len() < 4 || held.len() >= 4);
            if !a_team && all.len() >= cluster::Role::FEWEST {
                body += &form(
                    "/cluster/team",
                    &group(
                        "A team",
                        "",
                        "Boxes that build something together: one hands out the work, one writes it, one tests it, and one runs it. The first four boxes get the four roles. With three boxes, the third tests and runs.",
                    ),
                    "Make this cluster a team",
                );
            }
            if all.iter().any(|one| one.role.is_some()) {
                let boxes: String = all.iter().map(|one| option(Some(&one.id), &one.name)).collect();
                let roles: String = cluster::Role::EVERY
                    .iter()
                    .map(|role| option(Some(role.name()), role.called()))
                    .collect();
                let rows =
                    select("Box", "id", &boxes) + &select("Role", "role", &(roles + &option(Some(""), "No role")));
                body += &small_form(
                    "/cluster/role",
                    &group(
                        "Give a box a role",
                        &rows,
                        "A role is one box's: the box that had it has none after.",
                    ),
                    "Give it",
                );
            }
            let a_box = |boxes: &[Shown]| -> String {
                let options: String = boxes.iter().map(|one| option(Some(&one.id), &one.name)).collect();
                select("Box", "id", &options)
            };
            let name = field(
                "New name",
                "name",
                "text",
                "",
                r#"maxlength="63" autocapitalize="none" autocomplete="off" spellcheck="false""#,
            );
            body += &small_form(
                "/cluster/rename",
                &group(
                    "Give a box a name",
                    &(a_box(&self.boxes.members()) + &name),
                    "Small letters, numbers and dashes. A box named desk is at desk.local",
                ),
                "Give it",
            );
            let remove = small_form(
                "/cluster/remove",
                &group(
                    "Take a box out",
                    &a_box(&others),
                    &format!("It keeps its own data. {TRUST_AGAIN}"),
                ),
                "Take it out",
            );
            body += &first_in_form(
                &remove,
                &format!(
                    r#"data-sure="Take this box out of the cluster?" data-lost="{TRUST_AGAIN} To have this box back, it has to be accepted again.""#
                ),
            );
        }
        if is_owner(who) {
            body += &self.start_others();
            body += &self.pass_form();
            body += &self.power_form();
        }
        Answer::page(200, self.page(who, "/cluster", "Cluster", &body))
    }

    /// The switch that lets machines with no disk start from this box over
    /// the network (#715), for an Owner: on the Cluster page, and on the
    /// first page of a box that is by itself, which has no Cluster page.
    pub(super) fn start_others(&self) -> String {
        let Ok(Response::Netboot { on }) = self.ask(&Request::Netboot {}) else {
            return String::new();
        };
        let hint = "A machine with no disk, set to start from the network, gets pipeOS from this box and runs it \
                    in memory. It keeps nothing, and waits here to be accepted at every start. This box gives out no \
                    network addresses: the router still does. While this box is switched off, those machines cannot \
                    start.";
        let rows = if on {
            let sure = r#" data-sure="Stop starting machines from this box?" data-lost="The machines that run now go on. One that is switched on after this finds nothing to start from.""#;
            let off = press(
                "/cluster/start-others",
                sure,
                &hidden("on", "no"),
                &button(Look::Soft, "Turn off"),
            );
            row(&icon("yes", "ok"), "Machines may start from this box", "", &off)
        } else if let Some(other) = self.boxes.another_serves() {
            // one box of a cluster starts them: a press here moves it
            let on = press(
                "/cluster/start-others",
                "",
                &hidden("on", "yes"),
                &button(Look::Soft, "Start them from this box instead"),
            );
            row(&icon("box", ""), &format!("They start from {other}"), "", &on)
        } else {
            let on = press(
                "/cluster/start-others",
                "",
                &hidden("on", "yes"),
                &button(Look::Soft, "Let machines start from this box"),
            );
            row(&icon("no", ""), "It is off", "", &on)
        };
        group("Machines with no disk", &rows, hint)
    }

    pub(super) fn set_start_others(&self, who: &Account, asked: &Asked) -> Answer {
        let on = asked.typed("on") == "yes";
        let set = self.ask(&Request::SetNetboot { on });
        // the list says which box it is, and the others are told from it
        let set = set.and_then(|done| self.boxes.list_changed().map(|()| done));
        match set {
            Ok(_) if self.boxes.in_a_cluster() => Answer::go_to("/cluster"),
            Ok(_) => Answer::go_to("/"),
            Err(why) => self.cluster(who, &why),
        }
    }

    /// The boxes that were taken out, with what each was given: names, and
    /// never a password or a key. Listed until an Owner says it is done.
    pub(super) fn removed(&self, who: &Account) -> Result<Answer, String> {
        let (taken, silent) = self.boxes.gather_taken_out()?;
        // a box by itself with nothing to see to has no such page either
        if taken.is_empty() && !self.boxes.in_a_cluster() {
            return Ok(Answer::go_to("/"));
        }
        let mut body = String::new();
        for gone in &taken {
            let mut rows: String = gone
                .accounts
                .iter()
                .map(|name| row(&icon("person", ""), name, "Their account was copied to it", ""))
                .collect();
            for key in &gone.keys {
                let what = format!("The {} key", key_called(key));
                rows += &row(&icon("key", ""), &what, "It was given this key", "");
            }
            if rows.is_empty() {
                rows = row(&icon("yes", "ok"), "No account and no key was copied to it", "", "");
            }
            let hint = format!(
                "Taken out on {}. Whoever has {name} may be able to read these there. A key somebody could have \
                 read there should be replaced where it came from: make a new one there, end the old one, and \
                 type the new one in under Secrets. Give each person listed a new password.",
                moment(gone.at),
                name = gone.name
            );
            body += &group(&format!("{} was taken out", gone.name), &rows, &hint);
            body += &small_form(
                "/cluster/removed/done",
                &hidden("id", &gone.id),
                &format!("{} is done", gone.name),
            );
        }
        if taken.is_empty() {
            let row = row(&icon("yes", "ok"), "Nothing is left to see to", "", "");
            body = group("", &row, "");
        } else if !silent.is_empty() {
            let why = format!(
                "the list may not be whole: {} did not answer. Read it again when every box answers.",
                silent.join(", ")
            );
            body = problem(&why, Warning::BoxTakenOut) + &body;
        }
        Ok(Answer::page(200, self.page(who, "/cluster", "Taken out", &body)))
    }

    pub(super) fn accept_boxes(&self, who: &Account, asked: &Asked) -> Answer {
        let ids: Vec<&str> = asked.form.keys().map(String::as_str).collect();
        let problems = self.boxes.accept(&ids);
        self.cluster_changed(
            who,
            if problems.is_empty() {
                Ok(())
            } else {
                Err(problems.join("; "))
            },
        )
    }

    pub(super) fn cluster_changed(&self, who: &Account, done: Result<(), String>) -> Answer {
        match done {
            Ok(()) => Answer::go_to("/cluster"),
            Err(why) => self.cluster(who, &why),
        }
    }

    /// On a box that waits, the digits to compare with another box's page.
    pub(super) fn digits_here(&self) -> String {
        let rows: String = self
            .boxes
            .digits_here()
            .into_iter()
            .map(|digits| row(&icon("boxes", ""), &format!("Check {}", six(digits)), "", ""))
            .collect();
        if rows.is_empty() {
            return rows;
        }
        group(
            "Another box can take this one in",
            &rows,
            "Compare this with that box’s page, and accept it there. Then there is nothing to do here.",
        )
    }

    /// A box that joined a cluster and has no people of its own.
    pub(super) fn nobody_here(&self) -> Answer {
        let rows: String = self
            .boxes
            .members()
            .iter()
            .filter(|one| !one.is_this)
            .map(|one| {
                let end = link_button(Look::Soft, &format!("https://{}.local/", one.name), "Open");
                let second = if one.up { "" } else { "Not answering" };
                row(&icon("box", ""), &one.name, second, if one.up { &end } else { "" })
            })
            .collect();
        if self.has_no_disk() {
            let body = hero(
                &icon("boxes", "big"),
                &format!("This is {}", self.name_or_default()),
                "It is a machine with no disk, and part of a cluster until it stops. Sign in on a box that has a disk.",
            ) + &group("The other boxes", &rows, "");
            return Answer::page(200, alone("Part of a cluster", None, &body));
        }
        let body = hero(
            &icon("boxes", "big"),
            &format!("This is {}", self.name_or_default()),
            "It is part of a cluster, and nobody has an account on it. Sign in on the box you were using.",
        ) + &group("The other boxes", &rows, "")
            + &group(
                "If this box replaces one that died",
                &page_link(&icon("down", ""), "Restore a box onto it", "/setup/back"),
                "Plug the USB drive with that box’s backups into this one first. Its recovery code is needed.",
            );
        Answer::page(200, alone("Part of a cluster", None, &body))
    }
}

/// A key's name as a person knows it.
fn key_called(name: &str) -> &str {
    if name == door::PIPE_CLUSTER_SHARED_AS {
        return "pipe cluster";
    }
    let found = door::KEYS.iter().find(|(key, _)| *key == name);
    found.map_or(name, |(_, called)| called)
}

/// Removing a box replaces the authority for `pipeos.local`
/// (`docs/cluster.md` section 8).
pub(super) const TRUST_AGAIN: &str =
    "Every phone and computer that trusted pipeos.local will be asked to trust it again.";

/// The jobs of a box that is down, as it last said them.
fn not_running(name: &str, heard: Option<&HeardJobs>) -> String {
    let title = format!("Not running while {name} is down");
    let Some(heard) = heard else {
        let row = row(&icon("clock", ""), "Its jobs are not known", "", "");
        return group(&title, &row, &format!("{name} has not said which jobs it has."));
    };
    let mut rows: String = heard
        .jobs
        .iter()
        .map(|job| {
            let second = match (&job.next, job.running) {
                (_, true) => "Was running".to_string(),
                (Some(next), false) => format!("Was to run next {next}"),
                (None, false) => "No time set for it".to_string(),
            };
            row(&icon("clock", ""), &job.name, &second, "")
        })
        .collect();
    if rows.is_empty() {
        rows = row(&icon("yes", "ok"), "It had no jobs", "", "");
    }
    let hint = format!("As {name} last said, on {}.", moment(heard.at));
    group(&title, &rows, &hint)
}

/// The verdict on the cluster: whether every box answers and none says of
/// itself that it needs somebody.
fn as_a_whole(members: &[Shown], listened: bool) -> String {
    if !listened && members.iter().any(|one| !one.up) {
        return verdict("", "Looking for the other boxes", "A moment.");
    }
    let needs: Vec<String> = members
        .iter()
        .filter_map(|one| match (one.up, one.well) {
            (false, _) => Some(format!("{} is not answering.", one.name)),
            (true, Some(false)) => Some(format!("{} needs somebody.", one.name)),
            _ => None,
        })
        .collect();
    if needs.is_empty() {
        let text = "Every box answers, and none says that it needs somebody.";
        verdict(&icon("yes", "big ok"), "The cluster is working", text)
    } else {
        verdict(&icon("no", "big bad"), "The cluster needs somebody", &needs.join(" "))
            + &help::line(Warning::ClusterNeeds)
    }
}

/// Notices, waiting reviews and jobs of every box in one list, each marked
/// with its box and leading there. Each box has left out what this person's
/// role on it does not open.
fn one_list(work: &[(Shown, Theirs<Work>)]) -> String {
    let link = |one: &Shown, path: &str| {
        let at = if one.is_this {
            String::new()
        } else {
            format!("https://{}.local", one.name)
        };
        link_button(Look::Soft, &(at + path), "Open")
    };
    let each = || {
        work.iter().filter_map(|(one, work)| match work {
            Theirs::Shown(work) => Some((one, work, format!("On {}", one.name))),
            _ => None,
        })
    };
    let mut rows = String::new();
    for (one, work, on) in each() {
        for notice in &work.notices {
            rows += &warning_row(&icon("no", "bad"), notice, &on, &link(one, "/"), Warning::ClusterNeeds);
        }
    }
    for (one, work, on) in each() {
        for waiting in &work.waiting {
            let name = format!("{} waits for approval", waiting.job);
            let second = format!("{on}, run on {}", moment(waiting.run));
            rows += &row(&icon("file", ""), &name, &second, &link(one, "/results"));
        }
    }
    for (one, work, on) in each() {
        for job in &work.jobs {
            let second = match (&job.next, job.running) {
                (_, true) => format!("{on}, running now"),
                (Some(next), false) => format!("{on}, next {next}"),
                (None, false) => on.clone(),
            };
            rows += &row(&icon("clock", ""), &job.name, &second, &link(one, "/jobs"));
        }
    }
    if rows.is_empty() {
        rows = row(&icon("yes", "ok"), "Nothing to show", "", "");
    }
    let names = |which: fn(&Theirs<Work>) -> bool| -> String {
        let found = work.iter().filter(|(_, work)| which(work));
        found.map(|(one, _)| one.name.as_str()).collect::<Vec<_>>().join(", ")
    };
    let mut hint = Vec::new();
    let strange = names(|work| matches!(work, Theirs::NoAccount));
    if !strange.is_empty() {
        hint.push(format!(
            "Nothing is shown of the boxes you have no account on: {strange}."
        ));
    }
    let silent = names(|work| matches!(work, Theirs::Silent));
    if !silent.is_empty() {
        hint.push(format!("Not in this list, because they did not say: {silent}."));
    }
    let hint = hint.join(" ");
    group("On every box", &rows, &hint)
}

fn member(one: &Shown, empty: bool) -> String {
    let mut second = Vec::new();
    if one.up {
        second.push(match one.well {
            Some(true) => "Working".to_string(),
            Some(false) => "Needs somebody".to_string(),
            None => "Here".to_string(),
        });
        if one.has_name {
            second.push("answers to pipeos.local".into());
        }
    }
    if let Some(role) = one.role {
        second.insert(0, role.called().to_string());
    }
    if one.no_work {
        second.push("a program on a computer, does no work".into());
    }
    if one.up {
        match one.works_until {
            Some(until) => second.push(format!("no disk, work only, until {}", moment(until))),
            None if one.no_disk => second.push("no disk".into()),
            None => {}
        }
        if !one.version.is_empty() {
            second.push(format!("version {}", one.version));
        }
    } else {
        second.push(match one.seen {
            Some(at) => format!("Not answering, last seen {}", moment(at)),
            None => "Not answering".into(),
        });
    }
    let picture = match (one.up, one.well) {
        (false, _) | (_, Some(false)) => icon("no", "bad"),
        _ => icon("yes", "ok"),
    };
    let end = if one.is_this {
        status("quiet", "This box")
    } else if one.up && empty && !one.no_disk && !one.no_work {
        link_button(
            Look::Soft,
            &format!("https://{}.local/setup/back", one.name),
            "Restore a box onto it",
        )
    } else if one.up {
        link_button(Look::Soft, &format!("https://{}.local/", one.name), "Open")
    } else {
        String::new()
    };
    match (one.up, one.well) {
        (false, _) => warning_row(&picture, &one.name, &second.join(", "), &end, Warning::BoxSilent),
        (true, Some(false)) => warning_row(&picture, &one.name, &second.join(", "), &end, Warning::ClusterNeeds),
        _ => row(&picture, &one.name, &second.join(", "), &end),
    }
}

/// A result: whether it is right, the two times, and what they come to.
fn measured(one: &Measured) -> String {
    let largest = one.records.last().map_or_else(String::new, |gap| {
        format!(", the largest {} after {}", gap.size, spaced(gap.after))
    });
    let found = format!(
        "{} primes and {} record gaps below {}{largest}",
        spaced(one.primes),
        one.records.len(),
        words(one.limit)
    );
    let mut rows = if one.right {
        row(&icon("yes", "ok"), "Right: it is what is published", &found, "")
    } else {
        warning_row(
            &icon("no", "bad"),
            "Wrong: it is not what is published",
            &found,
            "",
            Warning::MeasureWrong,
        )
    };
    rows += &row("", &format!("This box alone: {}", seconds(one.alone)), "", "");
    if one.boxes > 1 {
        let part = 100.0 * one.joining.as_secs_f64() / one.together.as_secs_f64().max(0.001);
        rows += &row(
            "",
            &format!("{} boxes together: {}", one.boxes, seconds(one.together)),
            &format!("{:.1} times faster, of {} at most", one.faster(), one.boxes),
            "",
        );
        rows += &row(
            "",
            &format!(
                "Joining the pieces: {:.1} thousandths of a second",
                one.joining.as_secs_f64() * 1000.0
            ),
            &format!("{part:.2} percent of the time. One box does it, however many there are"),
            "",
        );
    }
    if one.busy {
        rows += &warning_row(
            &icon("no", "warn"),
            "The box had other work",
            "This goes after everything else, so its times say less",
            "",
            Warning::MeasureWrong,
        );
    }
    rows += &strip(&one.shares, &one.pieces);
    rows += &copy_line(&one.line());
    let hint = if one.limit == STANDARD {
        "The line at the end is the whole result, to hold beside another cluster’s."
    } else {
        "A short try. Its times are not for comparing."
    };
    group("How the boxes work together", &rows, hint)
}

/// The numbers from nothing to the limit as a strip, each piece in the
/// colour of the box that sieved it, and under it which box has which.
fn strip(shares: &[Share], pieces: &[Option<usize>]) -> String {
    let said = |share: &Share| {
        let lost = if share.lost { ", stopped answering" } else { "" };
        format!("{}: {} pieces{lost}", share.name, share.pieces)
    };
    let boxes: Vec<String> = shares.iter().map(said).collect();
    html::strip("Which box sieved which piece", pieces, &boxes)
}

fn seconds(took: Duration) -> String {
    format!("{:.1} seconds", took.as_secs_f64())
}

/// A limit in words, as the choice and the result have it.
fn words(limit: u64) -> String {
    match limit {
        10_000_000_000 => "ten billion".into(),
        100_000_000_000 => "a hundred billion".into(),
        1_000_000_000_000 => "a thousand billion".into(),
        other => spaced(other),
    }
}

/// A number with a comma between thousands.
fn spaced(number: u64) -> String {
    let digits = number.to_string();
    let mut spaced = String::new();
    for (at, digit) in digits.char_indices() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            spaced.push(',');
        }
        spaced.push(digit);
    }
    spaced
}

fn six(digits: u32) -> String {
    format!("{:03} {:03}", digits / 1000, digits % 1000)
}
