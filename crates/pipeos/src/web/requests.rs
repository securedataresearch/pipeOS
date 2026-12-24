//! Requests for jobs (#389): a Reviewer says what a job should do, an Owner
//! answers yes or no, and may make the job. What was typed is only ever
//! shown: a new job made from a request has no script until an Owner writes
//! one.

use door::{Account, JobRequest, Request, Response, Role};

use super::Web;
use super::help::Warning;
use super::html::{
    Look, NO_ENTER, buttons, choosing_button, entry, field, form_of, group, hidden, icon, input, is_owner, lines_field,
    link_button, problem, row, small_form, words_row,
};
use super::http::{Answer, Asked};
use super::jobs::JobDraft;
use super::pages::moment;
use crate::asks::NOT_AN_ANSWER;

/// How many answers a person's first page shows, the latest first.
const TOLD: usize = 5;

impl Web {
    fn job_requests(&self) -> Result<Vec<JobRequest>, String> {
        match self.ask(&Request::JobRequests {})? {
            Response::JobRequests { requests } => Ok(requests),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// An Owner sees every request, and anyone else their own.
    pub(super) fn requests(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let mut all = self.job_requests()?;
        all.reverse();
        let mut body = problem(why, Warning::RequestRefused);
        if is_owner(who) {
            let (waiting, answered): (Vec<_>, Vec<_>) = all.iter().partition(|one| one.answer.is_none());
            for one in &waiting {
                body += &to_answer(one);
            }
            if waiting.is_empty() {
                let none = row(&icon("yes", "ok"), "No request waits for an answer", "", "");
                body += &group("Requests", &none, "");
            }
            if !answered.is_empty() {
                let rows: String = answered
                    .iter()
                    .map(|one| {
                        let end = if one.answer.as_ref().is_some_and(|answer| answer.yes) {
                            make_it(one)
                        } else {
                            String::new()
                        };
                        let second = format!("Asked by {}. {}", one.by, state(one));
                        row(&mark(one), &one.name, &second, &end)
                    })
                    .collect();
                body += &group("Answered", &rows, "");
            }
        } else {
            let fields = field("A short name", "name", "text", "", r#"maxlength="60""#)
                + &lines_field(
                    "What should it do, and how often?",
                    "words",
                    r#"rows="4" required maxlength="2000""#,
                    "",
                );
            let hint =
                "Say what it starts from, what you want back and who looks at it. An Owner reads this and answers.";
            body += &small_form("/requests/ask", &group("Ask for a job", &fields, hint), "Send");
            let rows: String = all
                .iter()
                .filter(|one| one.by == who.name)
                .map(|one| row(&mark(one), &one.name, &state(one), "") + &words_row(&one.words))
                .collect();
            if !rows.is_empty() {
                body += &group("Your requests", &rows, "");
            }
        }
        Ok(Answer::page(200, self.page(who, "/requests", "Requests", &body)))
    }

    pub(super) fn ask_for_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let ask = Request::AskForJob {
            name: asked.typed("name").into(),
            words: asked.typed("words").into(),
            by: who.name.clone(),
        };
        match self.ask(&ask) {
            Ok(_) => Ok(Answer::go_to("/requests")),
            Err(why) => self.requests(who, &why),
        }
    }

    pub(super) fn answer_request(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let yes = match asked.typed("answer") {
            "yes" => true,
            "no" => false,
            _ => return self.requests(who, "answer yes or no"),
        };
        let Ok(id) = asked.typed("id").parse() else {
            return self.requests(who, "there is no such request");
        };
        let answer = Request::AnswerRequest {
            id,
            yes,
            words: asked.typed("words").into(),
            by: who.name.clone(),
        };
        match self.ask(&answer) {
            Ok(_) => Ok(Answer::go_to("/requests")),
            Err(why) => self.requests(who, &why),
        }
    }

    /// A new job with a request's name, its words beside it, and no script.
    pub(super) fn job_from_request(&self, who: &Account, id: &str) -> Result<Answer, String> {
        // the table lets an Owner alone open this; a request is not shown to
        // anyone else by it either
        let found = self.job_requests()?.into_iter().find(|one| one.id.to_string() == id);
        let Some(one) = found.filter(|_| who.role == Role::Owner) else {
            return self.requests(who, "there is no such request");
        };
        let name = job_name(&one.name);
        let draft = JobDraft {
            job: None,
            new: true,
            name: &name,
            script: "",
            when: None,
            printed: "",
        };
        let asked = row(
            &icon("person", ""),
            &one.name,
            &format!("Asked by {} on {}", one.by, moment(one.at)),
            "",
        ) + &words_row(&one.words);
        let asked = group(
            "What was asked",
            &asked,
            "Nothing of this is run. The job does what you write in its script.",
        );
        Ok(self.job_form_after(who, &draft, &asked))
    }

    /// The row on an Owner's first page while requests wait for an answer.
    pub(super) fn waiting_requests(&self) -> String {
        let waiting = self
            .job_requests()
            .map_or(0, |all| all.iter().filter(|one| one.answer.is_none()).count());
        let title = match waiting {
            0 => return String::new(),
            1 => "Somebody asks for a job".to_string(),
            more => format!("{more} requests for a job wait"),
        };
        let end = &link_button(Look::Soft, "/requests", "See requests");
        row(&icon("person", ""), &title, "Say yes or no, and they are told", end)
    }

    /// What a person's first page says of the requests they made that have an
    /// answer.
    pub(super) fn answered(&self, who: &Account) -> String {
        let Ok(mut all) = self.job_requests() else {
            return String::new();
        };
        all.retain(|one| one.by == who.name && one.answer.is_some());
        all.sort_by_key(|one| std::cmp::Reverse(one.answer.as_ref().map(|answer| answer.at)));
        let rows: String = all
            .iter()
            .take(TOLD)
            .map(|one| row(&mark(one), &one.name, &state(one), ""))
            .collect();
        if rows.is_empty() {
            return rows;
        }
        group("Your requests, answered", &rows, "")
    }
}

/// One that waits, with what an Owner can do with it. The first button is
/// there for the Enter key, which would press the next one: an answer is
/// given once, and by nobody by accident.
fn to_answer(one: &JobRequest) -> String {
    let second = format!("Asked by {} on {}", one.by, moment(one.at));
    let rows = row(&icon("person", ""), &one.name, &second, &make_it(one)) + &words_row(&one.words);
    let words = entry(
        "A few words for them, if you like",
        &input("text", "words", "", r#"maxlength="200""#),
    );
    let id = one.id;
    let choices =
        choosing_button(Look::Soft, "answer", "no", "No") + &choosing_button(Look::Main, "answer", "yes", "Yes");
    let inside = NO_ENTER.to_string() + &hidden("id", &id.to_string()) + &group("", &words, "") + &buttons(&choices);
    group("Waits for your answer", &rows, "") + &form_of("/requests/answer", "", &inside)
}

fn make_it(one: &JobRequest) -> String {
    link_button(Look::Soft, &format!("/jobs/one?request={}", one.id), "Make this job")
}

fn mark(one: &JobRequest) -> String {
    match &one.answer {
        Some(answer) if answer.yes => icon("yes", "ok"),
        Some(_) => icon("no", "bad"),
        None => icon("clock", ""),
    }
}

/// How a request stands, in a line.
fn state(one: &JobRequest) -> String {
    match &one.answer {
        Some(answer) => format!(
            "{}{}{} ({}, {})",
            if answer.yes { "Yes" } else { "No" },
            if answer.words.is_empty() { "" } else { ": " },
            answer.words,
            answer.by,
            moment(answer.at)
        ),
        None => "Waits for an answer".into(),
    }
}

/// A request's name as a job can have it: small letters, numbers and dashes.
fn job_name(name: &str) -> String {
    let small = name.to_lowercase();
    let parts: Vec<&str> = small
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .collect();
    let mut name = parts.join("-");
    name.truncate(63);
    name.trim_end_matches('-').into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_requests_name_becomes_one_a_job_can_have() {
        assert_eq!(job_name("Weekly hours, per person!"), "weekly-hours-per-person");
        assert_eq!(job_name("Ärger"), "rger");
        assert_eq!(job_name("???"), "");
    }
}
