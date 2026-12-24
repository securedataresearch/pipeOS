//! A task in words becomes a job (#387): the pages. An Owner fills in a
//! form, reads what would be sent to Anthropic, sends it, and then sees the
//! script and what a trial of it made, and adds it as a job or does not. A
//! job whose last run failed goes the same way. `pipeosd` does all of it
//! (`drafts.rs`); with the assistant off, none of this is shown.

use std::fs;
use std::path::{Path, PathBuf};

use door::{Account, Draft, Request, Response, Trial};

use super::Web;
use super::help::Warning;
use super::html::{esc, group, icon, problem, row, shown, warning_row};
use super::http::{Answer, Asked};
use super::jobs::a_file;
use super::pages::verdict;
use crate::asks::NOT_AN_ANSWER;
use crate::work::names;

/// The job that tries a script, whose folder of results holds what it left.
const TRIAL: &str = "assistant-tries";

const WRITE: &str = "/jobs/write";
const DRAFT: &str = "/jobs/draft";

/// A button that is a form of its own.
fn button(to: &str, hidden: &str, class: &str, says: &str) -> String {
    format!(r#"<form method="post" action="{to}">{hidden}<button class="btn {class}">{says}</button></form>"#)
}

fn hidden(name: &str, value: &str) -> String {
    format!(r#"<input type="hidden" name="{name}" value="{}">"#, esc(value))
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

/// What is sent to Anthropic for a draft, each in a row.
fn sent(draft: &Draft) -> String {
    let file = |name: &str, second: &str| row(&icon("file", ""), name, second, "");
    let mut rows = if draft.fix {
        file("The job's script", "All of it")
            + &file("Why its last run failed", &draft.why)
            + &file("What that run printed", "The end of it, with no key in it")
    } else {
        let mut rows = file("What the job should do", &draft.task) + &file("What should come out", &draft.wanted);
        for name in &draft.files {
            rows += &file(name, "The office's file: what is in it now, all of it");
        }
        rows
    };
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
            let end = format!(r#"<a class="btn" href="{DRAFT}">Open</a>"#);
            let second = match (draft.sent, draft.done) {
                (false, _) => "Not sent yet",
                (true, false) => "The assistant is writing it",
                (true, true) => "Waits for you: it is not a job yet",
            };
            body += &group(
                "From the assistant",
                &row(&icon("clock", ""), &draft.name, second, &end),
                "",
            );
        }
        body + &format!(r#"<div class="go"><a class="btn pill" href="{WRITE}">Describe a job in words</a></div>"#)
    }

    /// On the page of a job whose last run failed.
    pub(super) fn ask_to_look(&self, job: &str) -> String {
        if !matches!(self.the_draft(), Ok((true, _))) {
            return String::new();
        }
        let end = button("/jobs/look", &hidden("job", job), "", "Ask the assistant to look at it");
        group(
            "The last run did not work",
            &row(
                &icon("help", ""),
                "Have it put right",
                "You see what would be sent first",
                &end,
            ),
            "The script, why it failed and what it printed are sent to Anthropic. The job stays as it is until you \
             accept a change.",
        )
    }

    pub(super) fn write_form(&self, who: &Account, asked: Option<&Asked>, why: &str) -> Result<Answer, String> {
        let (on, draft) = self.the_draft()?;
        if !on {
            return Ok(Answer::go_to("/jobs"));
        }
        let typed = |field: &str| asked.map_or("", |asked| asked.typed(field));
        let area = |label: &str, name: &str, most: usize| {
            format!(
                // the first line end in a text area is not part of what is in it
                "<li><label class=\"entry\"><span>{label}</span><textarea name=\"{name}\" rows=\"5\" required maxlength=\"{most}\">\n{}</textarea></label></li>",
                esc(typed(name))
            )
        };
        let name = super::html::field(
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
                let on = if typed(&field).is_empty() { "" } else { " checked" };
                format!(
                    r#"<li><label class="row"><span class="text"><b>{}</b></span><input type="checkbox" name="{}"{on}></label></li>"#,
                    esc(name),
                    esc(&field)
                )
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
            let end = format!(r#"<a class="btn" href="{DRAFT}">Open</a>"#);
            let second = "Going on from here forgets it";
            body += &group("", &row(&icon("clock", ""), &draft.name, second, &end), "");
        }
        body += &format!(
            r#"<form method="post" action="{WRITE}" class="form">{}{}{}<div class="go"><button class="btn main pill">Continue</button></div></form>"#,
            group("The task", &task, ""),
            group(
                "The office's files it reads",
                &files,
                "The files you tick are sent to Anthropic, which makes Claude, with what you type here. Text files \
                 only, such as .txt or .csv. Nothing is sent until you have seen their names again."
            ),
            group(
                "The result",
                &area("What should come out?", "wanted", 2000),
                "The assistant may ask for another site, which you then allow or not."
            ),
        );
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

    pub(super) fn look_at_job(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let job = asked.typed("job");
        match self.ask(&Request::FixJob {
            job: job.into(),
            by: who.name.clone(),
        }) {
            Ok(_) => Ok(Answer::go_to(DRAFT)),
            Err(why) => self.one_job(who, job, &why),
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
            body = format!(r#"<div class="live" data-live="{DRAFT}/now" aria-live="polite">{body}</div>"#);
        }
        let title = if draft.fix {
            format!("A change to {}", draft.name)
        } else {
            format!("A new job: {}", draft.name)
        };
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
        let no = button("/jobs/draft/drop", "", "", "Do not");
        let answers = |yes: String| format!(r#"<div class="answers">{no}{yes}</div>"#);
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
            let send = button("/jobs/draft/send", &id, "main", "Send to Anthropic");
            return Ok(group(
                title,
                &sent(draft),
                "The assistant may ask for another site, which you then allow or not. It is given nothing else: no \
                 password or key, no other job, no accounts.",
            ) + &answers(send));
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
        if draft.fix {
            body += &shown(
                "What the job has now",
                &draft.was,
                &format!("Its last run did not work: {}.", draft.why),
            );
        }
        if !draft.script.is_empty() {
            let title = if draft.fix {
                "What the assistant proposes"
            } else {
                "The script"
            };
            body += &shown(title, &draft.script, "");
        }
        if let Some(tried) = &draft.tried {
            body += &self.trial(tried)?;
        }
        let asks: String = draft
            .asked
            .iter()
            .map(|site| {
                let end = button(
                    "/jobs/draft/allow",
                    &format!("{id}{}", hidden("site", site)),
                    "",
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
        Ok(body
            + &match draft.tried {
                Some(_) if draft.fix => answers(button("/jobs/draft/add", &id, "main", "Accept the change")),
                Some(_) => answers(button("/jobs/draft/add", &id, "main", "Add this job")),
                None => answers(String::new()),
            })
    }

    fn trial(&self, tried: &Trial) -> Result<String, String> {
        let (_, results) = self.the_jobs()?;
        let mut rows = match &tried.problem {
            None => row(&icon("yes", "ok"), "It ran to its end", "", ""),
            Some(why) => warning_row(&icon("no", "bad"), "It did not work", why, "", Warning::JobFailed),
        };
        let (_, files) = left(&results, tried);
        for name in &files {
            let to = format!("{DRAFT}/file?name={}", super::jobs::encoded(name));
            rows += &super::html::page_link(&icon("file", ""), name, &to);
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
            body += &shown("What it printed", tried.printed.trim(), "");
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
    fn sends(&self, id: u64) -> Result<Answer, String> {
        let (door, request) = (self.door.clone(), Request::SendDraft { id });
        let send = move || {
            // how it went is in the draft
            let _ = door.ask_within(&request, 2 * door::JOB_LIMIT + 4 * door::TIMEOUT);
        };
        std::thread::Builder::new().spawn(send).map_err(|e| e.to_string())?;
        std::thread::sleep(std::time::Duration::from_millis(700));
        Ok(Answer::go_to(DRAFT))
    }

    pub(super) fn draft_pressed(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let id = asked.typed("id").parse().unwrap_or(0);
        let by = who.name.clone();
        match asked.path.as_str() {
            "/jobs/draft/send" => self.sends(id),
            "/jobs/draft/allow" => {
                let site = asked.typed("site").into();
                match self.ask(&Request::AllowDraftSite { id, site, by }) {
                    Ok(_) => self.sends(id),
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
