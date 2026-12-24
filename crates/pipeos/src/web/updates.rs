//! The Updates page (#376): which version runs, whether there is a newer one,
//! what became of those that were tried, the way back, and the clock, which
//! is what makes the version list look out of date when it is wrong.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use door::{Account, Request, Response, Tried};

use super::help::{self, Warning};
use super::html::{alone, esc, group, icon, is_owner, picture, problem, row, warning_row};
use super::http::Answer;
use super::pages::{hero, moment, verdict};
use super::{Web, held};
use crate::asks::{Asks, NOT_AN_ANSWER};
use crate::boxes::{BackPlan, Boxes};
use crate::update::Offered;

/// How far the fetching and writing of a newer version is.
#[derive(Debug, Default, Clone)]
pub enum Installing {
    #[default]
    Not,
    /// Asked for; what is fetched is not known yet.
    Begun,
    /// It waits for other boxes (#432): which `turn` of asking this is, what
    /// for, and whether an Owner said to go on all the same.
    Waiting {
        turn: u64,
        why: String,
        anyway: bool,
    },
    Fetching(Offered),
    /// Written, and the box restarts into it.
    Restarting(String),
    /// Why it did not work, until the page has said so.
    Failed(String),
}

/// Whether every box of the cluster is being updated from here, one after
/// another.
#[derive(Debug, Clone, Default)]
pub(super) enum Everywhere {
    #[default]
    Not,
    /// The box that is updating now, by name, and the version.
    Now(String, String),
    /// The box that is going back now, by name (none for this one), and the
    /// version.
    Back(String, String),
    /// Where it stopped and why, until the page has said so.
    Failed(String),
}

/// How long one box may take to be back on the new version, and healthy.
const A_BOX_MAY_TAKE: Duration = Duration::from_secs(20 * 60);
/// How often a box that is updating is looked at.
const LOOKED_AT_EVERY: Duration = Duration::from_secs(5);

const EVERY_BOX: &str = "One box at a time, and this one last. The next is begun only when the one before is back on the new version and healthy, so a version that is not good stops at one box.";

const EVERY_BOX_BACK: &str = "One box at a time, and this one last. The next is begun only when the one before is back on its earlier version and healthy.";

/// Has one other box update or go back, as `ask` asks it to, and waits until
/// it is on `version` and healthy. An error is why it is not; `not_on` says
/// what it did when it restarted and is on another.
fn bring(
    boxes: &Boxes,
    id: &str,
    version: &str,
    ask: impl Fn() -> Result<bool, String>,
    not_on: impl Fn(&str) -> String,
) -> Result<(), String> {
    let began = Instant::now();
    // asked: it took the question. gone: it stopped answering after, which
    // is its restart, and from then on it is only watched
    let (mut asked, mut gone) = (false, false);
    loop {
        let all = boxes.members();
        let now = all
            .iter()
            .find(|one| one.id == id)
            .ok_or("it is no longer in the cluster")?;
        if now.up && now.version == version {
            // on it, so it has restarted, whether or not it was seen to be
            // away: one that goes back from here is not asked again
            gone = true;
            match now.well {
                Some(true) => return Ok(()),
                Some(false) => return Err(format!("it is on {version} and not healthy")),
                None => {}
            }
        } else if now.up && gone {
            return Err(not_on(&now.version));
        } else if !now.up {
            if !asked {
                return Err("it does not answer".into());
            }
            gone = true;
        } else {
            match ask() {
                Ok(true) => asked = true,
                Ok(false) if asked => {}
                Ok(false) => return Err("it does not answer".into()),
                Err(why) => return Err(why),
            }
        }
        if began.elapsed() > A_BOX_MAY_TAKE {
            return Err(format!(
                "it is not on {version} after {} minutes",
                A_BOX_MAY_TAKE.as_secs() / 60
            ));
        }
        thread::sleep(LOOKED_AT_EVERY);
    }
}

/// How often a box that waits for the others asks them again, and how often
/// it looks whether an Owner said something.
const ASKS_AGAIN: Duration = Duration::from_secs(5);
const LOOKS_AGAIN: Duration = Duration::from_millis(500);

/// Waits until no other box is updating or unwell, or an Owner says not to
/// wait; true when the update may begin, and then this box is one that
/// updates. One that another box asked for (`asked`) does not wait: why not
/// is what that box is told.
fn its_turn(boxes: &Boxes, state: &Mutex<Installing>, asked: bool) -> bool {
    static TURNS: AtomicU64 = AtomicU64::new(0);
    let turn = TURNS.fetch_add(1, Ordering::SeqCst);
    // pages that have only just started have not heard who is there
    while boxes.in_a_cluster() && !boxes.has_listened() {
        thread::sleep(LOOKS_AGAIN);
    }
    let mut waits = false;
    loop {
        // said before the others are asked: of two that begin at the same
        // moment neither goes on unseen
        boxes.set_updating(true);
        let held_by = boxes.held_back();
        {
            let mut now = held(state);
            let anyway = match &*now {
                Installing::Begun if !waits => false,
                Installing::Waiting { turn: its, anyway, .. } if *its == turn => *anyway,
                // called off
                _ => {
                    boxes.set_updating(false);
                    return false;
                }
            };
            if anyway || held_by.is_empty() {
                *now = Installing::Begun;
                return true;
            }
            boxes.set_updating(false);
            let why = held_by.join(", and for ");
            if asked {
                *now = Installing::Failed(format!("it waits for {why}"));
                return false;
            }
            *now = Installing::Waiting {
                turn,
                why,
                anyway: false,
            };
            waits = true;
        }
        let until = Instant::now() + ASKS_AGAIN;
        while Instant::now() < until {
            thread::sleep(LOOKS_AGAIN);
            if !matches!(&*held(state), Installing::Waiting { turn: its, anyway: false, .. } if *its == turn) {
                break;
            }
        }
    }
}

/// Begins installing the newest version this box is offered, on a thread.
/// False when one is being installed already, or waits to be.
fn begin(door: &Asks, boxes: &Arc<Boxes>, state: &Arc<Mutex<Installing>>, asked: bool) -> bool {
    {
        let mut now = held(state);
        if !matches!(*now, Installing::Not | Installing::Failed(_)) {
            return false;
        }
        *now = Installing::Begun;
    }
    let (door, boxes, state, failed) = (door.clone(), boxes.clone(), state.clone(), state.clone());
    let began = thread::Builder::new().spawn(move || {
        if !its_turn(&boxes, &state, asked) {
            return;
        }
        let ask = |request: &Request, limit| door.ask_within(request, limit);
        let done = crate::update::once(&ask, None, |offered| {
            *held(&state) = Installing::Fetching(offered.clone());
        });
        *held(&state) = match done {
            Ok(version) => Installing::Restarting(version),
            Err(why) => {
                boxes.set_updating(false);
                Installing::Failed(why)
            }
        };
    });
    if began.is_err() {
        *held(&failed) = Installing::Failed("the box is busy, try again in a moment".into());
    }
    true
}

const INSTALLS: &str = "The box fetches it and restarts into it, which takes a few minutes. If the new version is not healthy the box goes back to this one by itself.";

impl Web {
    /// One press: the newest version the box is offered is fetched, checked
    /// and written by `pipeosd`, and the box restarts into it. It goes on
    /// when the page is closed.
    pub(super) fn install(&self) -> Answer {
        begin(&self.door, &self.boxes, &self.installing, false);
        Answer::go_to("/updates")
    }

    /// An Owner was told what the box waits for, and updates it all the same.
    pub(super) fn install_anyway(&self) -> Answer {
        if let Installing::Waiting { anyway, .. } = &mut *held(&self.installing) {
            *anyway = true;
        }
        Answer::go_to("/updates")
    }

    /// An Owner calls off an update that waits.
    pub(super) fn do_not_install(&self) -> Answer {
        let mut now = held(&self.installing);
        if matches!(*now, Installing::Waiting { .. }) {
            *now = Installing::Not;
        }
        Answer::go_to("/updates")
    }

    /// One press for the whole cluster: every other box that is behind
    /// installs the newest version its own list offers, one after another,
    /// and then this box does. It stops at the first box that does not come
    /// back on it and healthy. It goes on when the page is closed.
    pub(super) fn install_everywhere(&self) -> Result<Answer, String> {
        let version = match self.ask(&Request::Offer {})? {
            Response::Offer { newer: Some(newer), .. } => newer,
            _ => release::Version::built_as_text(),
        };
        {
            let mut now = held(&self.everywhere);
            if matches!(*now, Everywhere::Now(..) | Everywhere::Back(..)) {
                return Ok(Answer::go_to("/updates"));
            }
            *now = Everywhere::Now(String::new(), version.clone());
        }
        let (boxes, door) = (self.boxes.clone(), self.door.clone());
        let (state, failed, installing) = (
            self.everywhere.clone(),
            self.everywhere.clone(),
            self.installing.clone(),
        );
        let began = thread::Builder::new().spawn(move || {
            let others = boxes.members().into_iter().filter(|one| !one.is_this);
            for one in others.filter(|one| one.version != version) {
                // one that is switched off when its turn comes is left out:
                // it would hold back every box after it
                let off = boxes.members().iter().any(|now| now.id == one.id && !now.up);
                if off && boxes.has_listened() {
                    continue;
                }
                *held(&state) = Everywhere::Now(one.name.clone(), version.clone());
                let ask = || boxes.ask_to_update(&one.id);
                let not_on = |on: &str| format!("it tried {version} and is back on {on}");
                if let Err(why) = bring(&boxes, &one.id, &version, ask, not_on) {
                    let why = format!("{}: {why}. The boxes after it were left as they are", one.name);
                    *held(&state) = Everywhere::Failed(why);
                    return;
                }
                eprintln!("pipeos: {} is on {version}, asked from here", one.name);
            }
            *held(&state) = Everywhere::Not;
            if version != release::Version::built_as_text() {
                begin(&door, &boxes, &installing, false);
            }
        });
        if began.is_err() {
            *held(&failed) = Everywhere::Failed("the box is busy, try again in a moment".into());
        }
        Ok(Answer::go_to("/updates"))
    }

    /// Another box of the cluster asked this one to update: it looks for
    /// the list, which may be a day old, and installs as its own button
    /// does. Why that did not work is kept for the box that asked.
    pub(super) fn update_if_asked(&self) {
        if self.boxes.update_wanted() {
            // an earlier try that nobody read about is not this one
            {
                let mut now = held(&self.installing);
                if matches!(*now, Installing::Failed(_)) {
                    *now = Installing::Not;
                }
            }
            let (door, boxes, installing) = (self.door.clone(), self.boxes.clone(), self.installing.clone());
            let began = thread::Builder::new().spawn(move || {
                // an old list is still a list: what it offers is installed
                let _ = crate::look::newest(|request| door.ask(request), None);
                begin(&door, &boxes, &installing, true);
            });
            if began.is_err() {
                self.boxes.update_failed("the box is busy");
            }
        }
        match &*held(&self.installing) {
            Installing::Failed(why) => self.boxes.update_failed(why),
            // an Owner here pressed the button, and it waits
            Installing::Waiting { why, .. } => self.boxes.update_failed(&format!("it waits for {why}")),
            _ => {}
        }
    }

    /// What the page says while a version is being installed, which it asks
    /// for again every two seconds.
    pub(super) fn installing_now(&self, owner: bool) -> Option<String> {
        let (title, text) = match held(&self.installing).clone() {
            Installing::Not => match held(&self.everywhere).clone() {
                Everywhere::Now(name, version) if name.is_empty() => {
                    (format!("Updating every box to {version}"), EVERY_BOX.to_string())
                }
                Everywhere::Now(name, version) => (format!("Updating {name} to {version}"), EVERY_BOX.to_string()),
                Everywhere::Back(name, version) if name.is_empty() => (
                    format!("Going back to {version}"),
                    "The box restarts now. This page goes on by itself when the box is back, and you sign in again."
                        .to_string(),
                ),
                Everywhere::Back(name, version) => {
                    (format!("Taking {name} back to {version}"), EVERY_BOX_BACK.to_string())
                }
                _ => return None,
            },
            Installing::Begun => ("Getting ready".to_string(), INSTALLS.to_string()),
            Installing::Waiting { why, .. } => {
                let text = format!(
                    "This box waits for {why}. It updates by itself when that is over. A box that is switched off is not waited for."
                );
                let buttons = if owner {
                    r#"<form method="post" action="/updates/anyway" class="form"><div class="go"><button class="btn">Update this box anyway</button></div></form><form method="post" action="/updates/not-now" class="form"><div class="go"><button class="btn">Do not update now</button></div></form>"#
                } else {
                    ""
                };
                let link = help::line(Warning::UpdateWaits);
                return Some(verdict(&picture(true), "Waiting to update", &text) + &link + buttons);
            }
            Installing::Fetching(offered) => {
                let have = std::fs::metadata(&offered.file).map_or(0, |about| about.len());
                if have < offered.size {
                    let part = have.saturating_mul(100) / offered.size.max(1);
                    (
                        format!("Fetching {}", offered.version),
                        format!("{part} of 100 parts are here. {INSTALLS}"),
                    )
                } else {
                    (
                        format!("Writing {}", offered.version),
                        "It is checked, written to the box and read back. Leave the box switched on.".into(),
                    )
                }
            }
            Installing::Restarting(version) => (
                format!("Restarting into {version}"),
                "This page goes on by itself when the box is back, and you sign in again.".into(),
            ),
            Installing::Failed(why) => {
                return Some(
                    problem(&why, Warning::UpdateFailed)
                        + r#"<div class="go"><a class="btn" href="/updates">Back to Updates</a></div>"#,
                );
            }
        };
        Some(verdict(&picture(true), &title, &text))
    }

    /// Fetches the version list now, and not at the daily look.
    pub(super) fn look_now(&self, who: &Account) -> Result<Answer, String> {
        match crate::look::newest(|request| self.ask(request), None) {
            Ok(()) => Ok(Answer::go_to("/updates")),
            Err(why) => self.updates(who, &why),
        }
    }

    pub(super) fn updates(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let Response::Versions {
            running,
            waiting,
            tried,
            ..
        } = self.ask(&Request::Versions {})?
        else {
            return Err(NOT_AN_ANSWER.into());
        };
        let Response::Offer {
            lab,
            newer,
            signed,
            problem: unknown,
            changes,
            ..
        } = self.ask(&Request::Offer {})?
        else {
            return Err(NOT_AN_ANSWER.into());
        };
        let Response::Clock { now, wrong, .. } = self.ask(&Request::Clock {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        // one that did not work is said once, here
        let failed = {
            let mut installing = held(&self.installing);
            match &*installing {
                Installing::Failed(why) => {
                    let why = why.clone();
                    *installing = Installing::Not;
                    Some(why)
                }
                _ => None,
            }
        };
        let stopped = {
            let mut everywhere = held(&self.everywhere);
            match &*everywhere {
                Everywhere::Failed(why) => {
                    let why = why.clone();
                    *everywhere = Everywhere::Not;
                    Some(why)
                }
                _ => None,
            }
        };
        let why = failed.as_deref().or(stopped.as_deref()).unwrap_or(why);
        if let Some(now) = self.installing_now(is_owner(who)) {
            let body = format!(
                r#"<div data-restarts><div class="live" data-live="/updates/now" aria-live="polite">{now}</div></div>"#
            );
            return Ok(Answer::page(200, self.page(who, "/updates", "Updates", &body)));
        }

        let rejected = tried.last().filter(|last| !last.kept);
        let (well, title, text) = match (&waiting, rejected, &newer, &unknown) {
            (Some(version), ..) => (
                true,
                format!("{version} is tried next"),
                "The box tries it the next time it starts.".to_string(),
            ),
            (None, Some(last), ..) => (
                true,
                format!("Back on {running}"),
                format!(
                    "{} was tried and did not stay{}. Your people and files are still here.",
                    last.version,
                    last.reason.as_ref().map_or(String::new(), |why| format!(": {why}"))
                ),
            ),
            (None, None, Some(newer), _) => (
                true,
                format!("{newer} is ready"),
                if is_owner(who) {
                    INSTALLS.into()
                } else {
                    "Nothing is installed by itself: an Owner installs it here.".into()
                },
            ),
            (None, None, None, Some(why)) => (
                true,
                format!("This box runs {running}"),
                format!("Whether there is a newer version is not known: {why}."),
            ),
            (None, None, None, None) => (
                true,
                "Up to date".into(),
                format!(
                    "{running} is the newest version, by the list of {}.",
                    signed.clone().unwrap_or_default()
                ),
            ),
        };
        let mut body = problem(why, Warning::UpdateFailed) + &verdict(&picture(well), &title, &text);
        match (&waiting, rejected, &newer, &unknown) {
            (None, Some(_), ..) => body += &help::line(Warning::VersionRejected),
            (None, None, None, Some(_)) => body += &help::line(Warning::VersionUnknown),
            _ => {}
        }
        if let (None, None, Some(newer)) = (&waiting, rejected, &newer)
            && !changes.is_empty()
        {
            let lines: String = changes
                .iter()
                .map(|line| row(&icon("yes", "ok"), line, "", ""))
                .collect();
            body += &group(&format!("What is new in {newer}"), &lines, "");
        }
        if let (None, None, Some(newer), true) = (&waiting, rejected, &newer, is_owner(who)) {
            body += &format!(
                r#"<form method="post" action="/updates/install" class="form"><div class="go"><button class="btn main pill">Install {}</button></div></form>"#,
                esc(newer)
            );
        }
        // one press for every box, where another is behind this one or would
        // be after it
        let aim = newer.clone().unwrap_or_else(|| running.clone());
        let behind = self
            .boxes
            .members()
            .iter()
            .any(|one| !one.is_this && one.version != aim);
        if behind && waiting.is_none() && is_owner(who) {
            body += &format!(
                r#"<form method="post" action="/updates/everywhere" class="form"><div class="go"><button class="btn pill">Update every box to {}</button></div><p class="quiet">{EVERY_BOX}</p></form>"#,
                esc(&aim)
            );
        }

        let mut versions = row(&icon("yes", "ok"), &running, "", r#"<span class="ok">Running</span>"#);
        // what there is to go back to; that there is nothing is no problem
        if let Ok(Response::GoBackPlan { version, .. }) = self.ask(&Request::GoBackPlan {}) {
            let end = r#"<a class="btn" href="/updates/back">Go back</a>"#;
            let end = if is_owner(who) { end } else { "" };
            versions += &row(
                &icon("down", ""),
                &version,
                "Kept on the box, so going back needs no download",
                end,
            );
        }
        versions += &tried
            .iter()
            .rev()
            .filter(|one| !one.kept)
            .map(not_kept)
            .collect::<String>();
        body += &group("Versions on this box", &versions, "");
        // another box may have a version to go back to when this one has none
        if self.boxes.in_a_cluster() && waiting.is_none() && is_owner(who) {
            body +=
                r#"<div class="go"><a class="btn pill" href="/updates/back-everywhere">Go back on every box</a></div>"#;
        }

        // with a list that is out of date the clock may be what is wrong
        let (second, odd) = match &wrong {
            None => (moment(now), unknown.is_some()),
            Some(why) => (format!("{}: {why}", moment(now)), true),
        };
        let set = r#"<form method="post" action="/updates/clock" data-clock><input type="hidden" name="seconds"><button class="btn">Set it from this device</button></form>"#;
        let end = if odd && is_owner(who) { set } else { "" };
        let mark = if wrong.is_none() {
            icon("yes", "ok")
        } else {
            icon("clock", "")
        };
        let clock = match wrong {
            None => row(&mark, "The box’s clock", &second, end),
            Some(_) => warning_row(&mark, "The box’s clock", &second, end, Warning::ClockWrong),
        };
        body += &group("The clock", &clock, "");

        let look = r#"<form method="post" action="/updates/look"><button class="btn">Look now</button></form>"#;
        let listed = signed.map_or("The box has no list yet".into(), |day| {
            format!("The box has the list of {day}")
        });
        let hint = if lab {
            "This is one of the lab’s boxes. It is also offered versions that are still being tried."
        } else {
            ""
        };
        body += &group(
            "The list of versions",
            &row(
                &icon("down", ""),
                "Looked for once a day",
                &listed,
                if is_owner(who) { look } else { "" },
            ),
            hint,
        );
        Ok(Answer::page(200, self.page(who, "/updates", "Updates", &body)))
    }

    /// What would happen, for the Owner to read before saying yes.
    pub(super) fn before_going_back(&self, who: &Account) -> Result<Answer, String> {
        let (version, lost) = match self.ask(&Request::GoBackPlan {}) {
            Ok(Response::GoBackPlan { version, lost, .. }) => (version, lost),
            Ok(_) => return Err(NOT_AN_ANSWER.into()),
            Err(why) => return self.updates(who, &why),
        };
        let lost = lost_rows(&lost);
        let lost = if lost.is_empty() {
            group("Lost", &row(&icon("yes", "ok"), "Nothing", "", ""), "")
        } else {
            group("Lost", &lost, "These are as they were before the update.")
        };
        let version = esc(&version);
        let body = verdict(
            "",
            &format!("Go back to {version}?"),
            "The box restarts once and is away for a few minutes. People, jobs and files stay.",
        ) + &lost
            + &format!(
                r#"<form method="post" action="/updates/back" class="form"><input type="hidden" name="version" value="{version}"><div class="go"><a class="btn" href="/updates">Stay</a> <button class="btn main">Go back</button></div></form>"#
            );
        Ok(Answer::page(200, self.page(who, "/updates", "Updates", &body)))
    }

    /// `version` is the one that was read and agreed to.
    pub(super) fn go_back(&self, who: &Account, version: &str) -> Result<Answer, String> {
        match self.ask(&Request::GoBackPlan {}) {
            Ok(Response::GoBackPlan { version: now, .. }) if now == version => {}
            Ok(_) => return self.updates(who, "the version to go back to is another one now; read it again"),
            Err(why) => return self.updates(who, &why),
        }
        match self.door.ask_within(&Request::GoBack {}, door::UPDATE_LIMIT) {
            Ok(Response::GoingBack { version, .. }) => {
                // the others wait for it, as for an update
                self.boxes.set_updating(true);
                let body = hero(
                    &picture(true),
                    &format!("Going back to {version}"),
                    "The box restarts now. This page goes on by itself when the box is back, and you sign in again.",
                );
                let body = format!("<div data-restarts>{body}</div>");
                Ok(Answer::page(200, alone("Restarting", None, &body)))
            }
            Ok(_) => Err(NOT_AN_ANSWER.into()),
            Err(why) => self.updates(who, &why),
        }
    }

    /// For each box, what going back would do there, for the Owner to read
    /// before saying yes to all of it.
    pub(super) fn before_going_back_everywhere(&self, who: &Account) -> Result<Answer, String> {
        if !self.boxes.in_a_cluster() {
            return Ok(Answer::go_to("/updates/back"));
        }
        let own = match self.ask(&Request::GoBackPlan {}) {
            Ok(Response::GoBackPlan { version, lost, .. }) => Ok((version, lost)),
            Ok(_) => return Err(NOT_AN_ANSWER.into()),
            Err(why) => Err(why),
        };
        let mine = self.boxes.members().into_iter().find(|one| one.is_this);
        let mine = mine.map_or_else(|| "This box".into(), |one| format!("{}, this box, last", one.name));
        let mut parts = String::new();
        let mut agreed = Vec::new();
        for (one, plan) in self.boxes.back_plans() {
            if let Ok((version, _)) = &plan {
                agreed.push(format!("{}:{version}", one.id));
            }
            parts += &what_going_back_does(&one.name, &plan);
        }
        parts += &what_going_back_does(&mine, &own);
        let can = !agreed.is_empty() || own.is_ok();
        let form = if can {
            format!(
                r#"<form method="post" action="/updates/back-everywhere" class="form"><input type="hidden" name="boxes" value="{}"><input type="hidden" name="version" value="{}"><div class="go"><a class="btn" href="/updates">Stay</a> <button class="btn main">Go back</button></div></form>"#,
                esc(&agreed.join(" ")),
                esc(own.as_ref().map_or("", |(version, _)| version)),
            )
        } else {
            r#"<div class="go"><a class="btn" href="/updates">Back to Updates</a></div>"#.into()
        };
        let (title, text) = if can {
            (
                "Go back on every box?",
                "One box at a time, and this one last. Each restarts once and is away for a few minutes. People, jobs and files stay. It stops at the first box that is not back and healthy.",
            )
        } else {
            ("No box can go back", "Each stays as it is, for the reason said below.")
        };
        let body = verdict("", title, text) + &parts + &form;
        Ok(Answer::page(200, self.page(who, "/updates", "Updates", &body)))
    }

    /// Every box of `agreed` ("id:version" each) goes back to the version
    /// that was read for it, one after another, and then this box to `own`,
    /// if it has one. It goes on when the page is closed.
    pub(super) fn go_back_everywhere(&self, who: &Account, agreed: &str, own: &str) -> Result<Answer, String> {
        if !own.is_empty() {
            match self.ask(&Request::GoBackPlan {}) {
                Ok(Response::GoBackPlan { version, .. }) if version == own => {}
                Ok(_) => return self.updates(who, "the version to go back to is another one now; read it again"),
                Err(why) => return self.updates(who, &why),
            }
        }
        let agreed: Vec<(String, String)> = agreed
            .split_whitespace()
            .filter_map(|one| one.split_once(':'))
            .map(|(id, version)| (id.into(), version.into()))
            .collect();
        let own = own.to_string();
        {
            let installing = held(&self.installing);
            let mut now = held(&self.everywhere);
            if matches!(*now, Everywhere::Now(..) | Everywhere::Back(..))
                || !matches!(*installing, Installing::Not | Installing::Failed(_))
            {
                return Ok(Answer::go_to("/updates"));
            }
            *now = Everywhere::Back(String::new(), own.clone());
        }
        let (boxes, door) = (self.boxes.clone(), self.door.clone());
        let (state, failed) = (self.everywhere.clone(), self.everywhere.clone());
        let began = thread::Builder::new().spawn(move || {
            for one in boxes.members().into_iter().filter(|one| !one.is_this) {
                let Some((_, version)) = agreed.iter().find(|(id, _)| *id == one.id) else {
                    continue;
                };
                // one that is switched off when its turn comes is left out
                let off = boxes.members().iter().any(|now| now.id == one.id && !now.up);
                if off && boxes.has_listened() {
                    continue;
                }
                *held(&state) = Everywhere::Back(one.name.clone(), version.clone());
                let ask = || boxes.ask_to_go_back(&one.id, version);
                let not_on = |on: &str| format!("it restarted and is still on {on}");
                if let Err(why) = bring(&boxes, &one.id, version, ask, not_on) {
                    let why = format!("{}: {why}. The boxes after it were left as they are", one.name);
                    *held(&state) = Everywhere::Failed(why);
                    return;
                }
                eprintln!("pipeos: {} is back on {version}, asked from here", one.name);
            }
            if own.is_empty() {
                *held(&state) = Everywhere::Not;
                return;
            }
            *held(&state) = Everywhere::Back(String::new(), own);
            // the others wait for it, as for an update
            boxes.set_updating(true);
            let why = match door.ask_within(&Request::GoBack {}, door::UPDATE_LIMIT) {
                Ok(Response::GoingBack { .. }) => return,
                Ok(_) => NOT_AN_ANSWER.into(),
                Err(why) => why,
            };
            boxes.set_updating(false);
            *held(&state) = Everywhere::Failed(why);
        });
        if began.is_err() {
            *held(&failed) = Everywhere::Failed("the box is busy, try again in a moment".into());
        }
        Ok(Answer::go_to("/updates"))
    }

    pub(super) fn set_clock(&self, who: &Account, seconds: &str) -> Result<Answer, String> {
        let Ok(seconds) = seconds.parse() else {
            return self.updates(who, "this device did not say what time it is");
        };
        match self.ask(&Request::SetClock { seconds }) {
            Ok(_) => Ok(Answer::go_to("/updates")),
            Err(why) => self.updates(who, &why),
        }
    }
}

/// A row for each part of what was saved that going back would lose.
fn lost_rows(lost: &[String]) -> String {
    lost.iter()
        .map(|part| {
            row(
                &icon("no", "bad"),
                &format!("Changes to the {part} since the update"),
                "",
                "",
            )
        })
        .collect()
}

/// One box on the page that asks whether every box goes back.
fn what_going_back_does(name: &str, plan: &BackPlan) -> String {
    let rows = match plan {
        Ok((version, lost)) => {
            let goes = row(&icon("down", ""), &format!("Goes back to {version}"), "", "");
            let lost = if lost.is_empty() {
                row(&icon("yes", "ok"), "Nothing is lost", "", "")
            } else {
                lost_rows(lost)
            };
            goes + &lost
        }
        Err(why) => row(&icon("no", ""), "Stays as it is", why, ""),
    };
    group(name, &rows, "")
}

fn not_kept(one: &Tried) -> String {
    let why = one.reason.as_deref().unwrap_or("It did not stay");
    warning_row(
        &icon("no", "bad"),
        &one.version,
        why,
        r#"<span class="bad">Rejected</span>"#,
        Warning::VersionRejected,
    )
}
