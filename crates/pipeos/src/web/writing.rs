//! A task in words becomes a job (#387): the pages. An Owner fills in a
//! form, reads what would be sent to Anthropic, sends it, and then sees the
//! script and what a trial of it made, and adds it as a job or does not.
//! `pipeosd` does all of it (`drafts.rs`); with the assistant off, none of
//! this is shown.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

use door::{Account, Draft, Request, Response, Trial};

use super::Web;
use super::help::Warning;
use super::html::{
    Look, alert, answers, button, buttons, choice_at_end, field, form, group, hidden, icon, labelled_link, lines_field,
    link_button, live, page_link, press, printed_row, problem, row, verdict, warning_row,
};
use super::http::{Answer, Asked};
use super::jobs::a_file;
use crate::asks::NOT_AN_ANSWER;
use crate::work::names;

/// The job that tries a script, whose folder of results holds what it left.
const TRIAL: &str = "assistant-tries";

const WRITE: &str = "/jobs/write";
const DRAFT: &str = "/jobs/draft";

/// A button that is a form of its own.
fn press_to(to: &str, hidden: &str, look: Look, words: &str) -> String {
    press(to, "", hidden, &button(look, words))
}

/// The way to the draft's page, from a row about it.
fn open(draft: &Draft) -> String {
    let label = format!("Open the new job {}", draft.name);
    labelled_link(&label, DRAFT)
}

/// Where what the trial left is, and the names of it.
fn left(results: &Path, tried: &Trial) -> (PathBuf, Vec<String>) {
    let folder = tried.run.map_or_else(PathBuf::new, |run| {
        results.join("tried").join(TRIAL).join(run.to_string())
    });
    let mut files = names(&folder);
    files.sort();
    (folder, files)
}

/// What a small file of words holds, to be shown under its name: nobody
/// should have to fetch a file to read two lines. None for a longer one, or
/// one that is not words.
fn short_text(path: &Path) -> Option<String> {
    /// The longest file that is shown, in bytes, and the most lines of it.
    const MOST: u64 = 2_000;
    const LINES: usize = 12;
    if fs::symlink_metadata(path).ok().filter(fs::Metadata::is_file)?.len() > MOST {
        return None;
    }
    let holds = String::from_utf8(fs::read(path).ok()?).ok()?;
    let words = !holds.trim().is_empty() && !holds.chars().any(|c| c.is_control() && c != '\n' && c != '\t');
    (words && holds.lines().count() <= LINES).then_some(holds)
}

/// What is sent to Anthropic for a draft, each in a row.
fn sent(draft: &Draft) -> String {
    let file = |name: &str, second: &str| row(&icon("file", ""), name, second, "");
    let mut rows = file("What the job should do", &draft.task) + &file("What should come out", &draft.wanted);
    for name in &draft.files {
        rows += &file(name, "The office's file: what is in it now, all of it");
    }
    rows += &file("The names of the box's programs", "");
    for site in &draft.sites {
        rows += &row(&icon("world", ""), site, "The assistant may reach it", "");
    }
    rows
}

impl Web {
    /// Whether the assistant is on, and what it was asked, if anything.
    pub(super) fn the_draft(&self) -> Result<(bool, Option<Draft>), String> {
        match self.ask(&Request::Draft {})? {
            Response::Draft { assistant, draft } => Ok((assistant, draft.map(|draft| *draft))),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// On the Jobs page: the way to the form, and to what was asked.
    pub(super) fn writing_on_jobs(&self) -> String {
        let Ok((true, draft)) = self.the_draft() else {
            return String::new();
        };
        let mut body = String::new();
        if let Some(draft) = draft {
            let second = match (draft.sent, draft.done) {
                (false, _) => "Not sent yet",
                (true, false) => "The assistant is writing it",
                (true, true) => "Waits for you: it is not a job yet",
            };
            body += &group(
                "From the assistant",
                &row(&icon("clock", ""), &draft.name, second, &open(&draft)),
                "",
            );
        }
        body + &buttons(&link_button(Look::Wide, WRITE, "Describe a job in words"))
    }

    pub(super) fn write_form(&self, who: &Account, asked: Option<&Asked>, why: &str) -> Result<Answer, String> {
        let (on, draft) = self.the_draft()?;
        if !on {
            return Ok(Answer::go_to("/jobs"));
        }
        let typed = |field: &str| asked.map_or("", |asked| asked.typed(field));
        let area = |label: &str, name: &str, most: usize| {
            let more = format!(r#"rows="5" required maxlength="{most}""#);
            lines_field(label, name, &more, typed(name))
        };
        let name = field(
            "Name",
            "job",
            "text",
            typed("job"),
            r#"autocapitalize="none" spellcheck="false" maxlength="63""#,
        );
        let task = name + &area("What should the job do?", "task", 4000);
        let mut files: String = self
            .office_files()?
            .iter()
            .map(|name| {
                let field = format!("file:{name}");
                let on = if typed(&field).is_empty() { "" } else { "checked" };
                choice_at_end(&field, on, name)
            })
            .collect();
        if files.is_empty() {
            files = row(
                &icon("file", ""),
                "There are no office files",
                "Put them on the Files page",
                "",
            );
        }
        let mut body = problem(why, Warning::JobRefused);
        if let Some(draft) = draft {
            let second = "Going on from here forgets it";
            body += &group("", &row(&icon("clock", ""), &draft.name, second, &open(&draft)), "");
        }
        let inside = group("The task", &task, "")
            + &group(
                "The office's files it reads",
                &files,
                "The files you tick are sent to Anthropic, which makes Claude, with what you type here. Text files \
                 only, such as .txt or .csv. Nothing is sent until you have seen their names again.",
            )
            + &group(
                "The result",
                &area("What should come out?", "wanted", 2000),
                "The assistant may ask for another site, which you then allow or not.",
            );
        body += &form(WRITE, &inside, "Continue");
        Ok(Answer::page(200, self.page(who, "/jobs", "Describe a job", &body)))
    }

    pub(super) fn write_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let files = asked
            .form
            .keys()
            .filter_map(|field| field.strip_prefix("file:"))
            .map(Into::into)
            .collect();
        let start = Request::StartDraft {
            name: door::job_name(asked.typed("job")),
            task: asked.typed("task").into(),
            wanted: asked.typed("wanted").into(),
            files,
            by: who.name.clone(),
        };
        match self.ask(&start) {
            Ok(_) => Ok(Answer::go_to(DRAFT)),
            Err(why) => self.write_form(who, Some(asked), &why),
        }
    }

    /// What was asked, and what came of it.
    pub(super) fn draft_page(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let (true, Some(draft)) = self.the_draft()? else {
            return Ok(Answer::go_to("/jobs"));
        };
        let mut body = self.draft_now(&draft)?;
        // while it is worked on, the page asks again by itself
        if draft.working {
            body = live(&format!("{DRAFT}/now"), &body);
        }
        let title = format!("A new job: {}", draft.name);
        let body = problem(why, Warning::JobRefused) + &body;
        Ok(Answer::page(200, self.page(who, "/jobs", &title, &body)))
    }

    /// The part of the draft's page that changes by itself.
    pub(super) fn draft_part(&self) -> Result<Answer, String> {
        let body = match self.the_draft()? {
            (true, Some(draft)) => self.draft_now(&draft)?,
            _ => String::new(),
        };
        Ok(Answer::page(200, body))
    }

    fn draft_now(&self, draft: &Draft) -> Result<String, String> {
        let id = hidden("id", &draft.id.to_string());
        let no = press_to("/jobs/draft/drop", "", Look::Soft, "Do not");
        let asked_with = |yes: String| answers(&format!("{no}{yes}"));
        if draft.working {
            return Ok(verdict(
                &icon("clock", "big"),
                "The assistant is writing",
                "It takes some minutes, and the box then tries the script. You can leave this page.",
            ));
        }
        if !draft.done {
            let title = if draft.sent {
                "It was cut off: send it again"
            } else {
                "Sent to Anthropic when you press the button"
            };
            let send = press_to("/jobs/draft/send", &id, Look::Main, "Send to Anthropic");
            return Ok(group(
                title,
                &sent(draft),
                "The assistant may ask for another site, which you then allow or not. It is given nothing else: no \
                 password or key, no other job, no accounts.",
            ) + &asked_with(send));
        }
        let mut body = String::new();
        if let Some(why) = &draft.problem {
            let none = warning_row(
                &icon("no", "bad"),
                "There is no script to add",
                why,
                "",
                Warning::JobRefused,
            );
            body += &group("", &none, "");
        }
        if !draft.note.is_empty() {
            let said = row(&icon("help", ""), "The assistant says", &draft.note, "");
            body += &group("", &said, "");
        }
        if !draft.script.is_empty() {
            let script = lines_field(
                "What the box will run",
                "script",
                r#"rows="12" readonly spellcheck="false""#,
                &draft.script,
            );
            body += &group("The script", &script, "");
        }
        if let Some(tried) = &draft.tried {
            body += &self.trial(tried)?;
        }
        let asks: String = draft
            .asked
            .iter()
            .map(|site| {
                let end = press_to(
                    "/jobs/draft/allow",
                    &format!("{id}{}", hidden("site", site)),
                    Look::Soft,
                    "Allow, and send again",
                );
                let second = "It was refused. What is sent can then go there too.";
                row(
                    &icon("world", ""),
                    &format!("The assistant asked for {site}"),
                    second,
                    &end,
                )
            })
            .collect();
        if !asks.is_empty() {
            body += &group("Needs you", &asks, "");
        }
        let yes = match &draft.tried {
            // what was typed is kept: it is sent as it is
            None => press_to("/jobs/draft/send", &id, Look::Main, "Try again"),
            Some(tried) => {
                let mut look = Look::Main;
                if tried.problem.is_some() {
                    look = Look::Soft;
                    body += &alert(
                        "The script did not work when the box tried it. You can still add it as a job, and \
                         change it before you run it.",
                    );
                }
                press_to("/jobs/draft/add", &id, look, "Add this job")
            }
        };
        Ok(body + &asked_with(yes))
    }

    fn trial(&self, tried: &Trial) -> Result<String, String> {
        let (_, results) = self.the_jobs()?;
        let mut rows = match &tried.problem {
            None => row(&icon("yes", "ok"), "It worked", "", ""),
            Some(why) => warning_row(&icon("no", "bad"), "It did not work", why, "", Warning::JobFailed),
        };
        let (folder, files) = left(&results, tried);
        for name in &files {
            let to = format!("{DRAFT}/file?name={}", super::jobs::encoded(name));
            rows += &page_link(&icon("file", ""), name, &to);
            if let Some(holds) = short_text(&folder.join(name)) {
                rows += &printed_row(&holds);
            }
        }
        if files.is_empty() {
            rows += &row(&icon("file", ""), "It left nothing", "", "");
        }
        for site in &tried.refused {
            let second = "No site is allowed in a trial. Once it is a job, the first page asks you.";
            rows += &row(&icon("world", ""), &format!("It asked for {site}"), second, "");
        }
        let mut body = group(
            "Tried on this box",
            &rows,
            "The box ran it as it runs a job, without the assistant, with no site allowed and in an empty folder.",
        );
        if !tried.printed.trim().is_empty() {
            body += &group("What it printed", &printed_row(tried.printed.trim()), "");
        }
        Ok(body)
    }

    pub(super) fn draft_file(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let Some([sending, mine]) = self.may_send(who) else {
            return Ok(super::pages::sorry(
                429,
                "Many files are being fetched. Try again in a moment.",
            ));
        };
        let (_, results) = self.the_jobs()?;
        let tried = self.the_draft()?.1.and_then(|draft| draft.tried);
        let (folder, files) = tried.map(|tried| left(&results, &tried)).unwrap_or_default();
        // only what is in the list: nothing that was typed becomes a path
        let name = asked.typed("name");
        if !files.iter().any(|file| file == name) {
            return self.draft_page(who, "that file is not there any more");
        }
        let path = folder.join(name);
        let body = fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        Ok(a_file(name, body).holding(sending).holding(mine))
    }

    /// Sends it, and does not wait: the assistant takes minutes.
    fn sends(&self, who: &Account, id: u64) -> Result<Answer, String> {
        let (door, request) = (self.door.clone(), Request::SendDraft { id });
        let (tell, told) = mpsc::channel();
        let send = move || {
            // how it went is in the draft; nobody hears this after a while
            let _ = tell.send(door.ask_within(&request, 2 * door::JOB_LIMIT + 4 * door::TIMEOUT));
        };
        std::thread::Builder::new().spawn(send).map_err(|e| e.to_string())?;
        // what stops it from being sent is said at once
        match told.recv_timeout(Duration::from_millis(700)) {
            Ok(Err(why)) => self.draft_page(who, &format!("nothing was sent: {why}")),
            _ => Ok(Answer::go_to(DRAFT)),
        }
    }

    pub(super) fn draft_pressed(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let id = asked.typed("id").parse().unwrap_or(0);
        let by = who.name.clone();
        match asked.path.as_str() {
            "/jobs/draft/send" => self.sends(who, id),
            "/jobs/draft/allow" => {
                let site = asked.typed("site").into();
                match self.ask(&Request::AllowDraftSite { id, site, by }) {
                    Ok(_) => self.sends(who, id),
                    Err(why) => self.draft_page(who, &why),
                }
            }
            "/jobs/draft/add" => {
                let name = self.the_draft()?.1.map(|draft| draft.name).unwrap_or_default();
                match self.ask(&Request::AddDraft { id, by }) {
                    Ok(_) => Ok(Answer::go_to(&format!("/jobs/one?job={name}"))),
                    Err(why) => self.draft_page(who, &why),
                }
            }
            _ => match self.ask(&Request::DropDraft {}) {
                Ok(_) => Ok(Answer::go_to("/jobs")),
                Err(why) => self.draft_page(who, &why),
            },
        }
    }
}
