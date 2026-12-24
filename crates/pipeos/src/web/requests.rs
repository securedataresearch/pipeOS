//! Requests for jobs (#389): a Reviewer says what a job should do, an Owner
//! answers yes or no, and may make the job. What was typed is only ever
//! shown: a new job made from a request has no script until an Owner writes
//! one.

use door::{Account, JobRequest, Request, Response, Role};

use super::Web;
use super::html::{esc, field, group, icon, is_owner, problem, row};
use super::http::{Answer, Asked};
use super::jobs::JobDraft;
use super::pages::{moment, small_form};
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
        self.requests_typed(who, why, "", "")
    }

    /// The same, with what a person typed still in the form.
    fn requests_typed(&self, who: &Account, why: &str, name: &str, words: &str) -> Result<Answer, String> {
        let mut all = self.job_requests()?;
        all.reverse();
        let mut body = problem(why);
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
                        let second = format!("Asked by {}. {}", asker(one), state(one));
                        row(&mark(one), &one.name, &second, &end)
                    })
                    .collect();
                body += &group("Answered", &rows, "");
            }
        } else {
            let fields = field("A short name", "name", "text", name, r#"maxlength="60""#)
                + &format!(
                    r#"<li><label class="entry"><span>What should it do, and how often?</span><textarea name="words" rows="4" required maxlength="2000">{}</textarea></label></li>"#,
                    esc(words)
                );
            let hint =
                "Say what it starts from, what you want back and who looks at it. An Owner reads this and answers.";
            body += &small_form("/requests/ask", &group("Ask for a job", &fields, hint), "Send");
            let rows: String = all
                .iter()
                .filter(|one| is_from(one, who))
                .map(|one| row(&mark(one), &one.name, &state(one), "") + &said(&one.words))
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
            Err(why) => self.requests_typed(who, &why, asked.typed("name"), asked.typed("words")),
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
            &format!("Asked by {} on {}", asker(&one), moment(one.at)),
            "",
        ) + &said(&one.words);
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
        let end = r#"<a class="btn" href="/requests">See requests</a>"#;
        row(&icon("person", ""), &title, "Say yes or no, and they are told", end)
    }

    /// What a person's first page says of the requests they made that have an
    /// answer.
    pub(super) fn answered(&self, who: &Account) -> String {
        let Ok(mut all) = self.job_requests() else {
            return String::new();
        };
        all.retain(|one| is_from(one, who) && one.answer.is_some());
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
    let second = format!("Asked by {} on {}", asker(one), moment(one.at));
    let rows = row(&icon("person", ""), &one.name, &second, &make_it(one)) + &said(&one.words);
    let words = r#"<li><label class="entry"><span>A few words for them, if you like</span><input type="text" name="words" maxlength="200"></label></li>"#;
    let id = one.id;
    format!(
        r#"{}<form method="post" action="/requests/answer" class="form"><button disabled hidden></button><input type="hidden" name="id" value="{id}">{}<div class="go"><button class="btn" name="answer" value="no">No</button><button class="btn main" name="answer" value="yes">Yes</button></div></form>"#,
        group("Waits for your answer", &rows, ""),
        group("", words, ""),
    )
}

/// Whether it is this account's: a name alone is not enough, since a removed
/// person's can be given to somebody new.
fn is_from(one: &JobRequest, who: &Account) -> bool {
    !one.left && one.by == who.name
}

/// Who asked, as an Owner reads it.
fn asker(one: &JobRequest) -> String {
    if one.left {
        format!("{} (an earlier account)", one.by)
    } else {
        one.by.clone()
    }
}

fn make_it(one: &JobRequest) -> String {
    format!(
        r#"<a class="btn" href="/jobs/one?request={}">Make this job</a>"#,
        one.id
    )
}

/// What somebody typed, as they laid it out.
fn said(words: &str) -> String {
    let lines: Vec<String> = words.lines().map(esc).collect();
    format!(
        r#"<li><div class="row"><span class="text">{}</span></div></li>"#,
        lines.join("<br>")
    )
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
