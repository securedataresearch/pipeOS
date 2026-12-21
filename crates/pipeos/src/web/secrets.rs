//! The keys the box holds for jobs (#521, #578): an Owner types one in, and
//! it is never shown again. It can be replaced and forgotten.

use door::{Account, Request, Response, Secret};

use super::Web;
use super::html::{esc, group, icon, problem, row};
use super::http::{Answer, Asked};
use crate::asks::NOT_AN_ANSWER;

impl Web {
    fn keys_held(&self, request: &Request) -> Result<Vec<String>, String> {
        match self.ask(request)? {
            Response::Keys { held } => Ok(held),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    pub(super) fn secrets(&self, who: &Account, why: &str) -> Result<Answer, String> {
        let held = self.keys_held(&Request::Keys {})?;
        let mut body = problem(why);
        let ask = |request: &Request, limit| self.door.ask_within(request, limit);
        let (version, _) = crate::assistant::state(&ask)?;
        let press = |to: &str, more: &str, button: &str| {
            format!(r#"<form method="post" action="{to}"{more}><button class="btn main">{button}</button></form>"#)
        };
        let assistant = match &version {
            Some(version) => {
                row(
                    &icon("yes", "ok"),
                    "The assistant is on",
                    &format!("Claude Code {version}, fetched from Anthropic"),
                    &press("/secrets/assistant", "", "Get the newest"),
                ) + &row(
                    &icon("no", ""),
                    "Turn it off",
                    "",
                    &press(
                        "/secrets/assistant/off",
                        r#" data-sure="Turn the assistant off?" data-lost="Its program is removed from this box. Jobs that use it stop working until it is on again.""#,
                        "Turn off",
                    ),
                )
            }
            None => row(
                &icon("no", ""),
                "The assistant is off",
                "",
                &press("/secrets/assistant", "", "Turn the assistant on"),
            ),
        };
        body += &group(
            "The assistant",
            &assistant,
            "Turning it on fetches Claude Code from Anthropic, about 300 MB. This page waits while it does. It needs the Claude key below.",
        );
        let together = self.boxes.in_a_cluster();
        let everywhere = if together {
            r#"<label class="quiet"><input type="checkbox" name="everywhere" checked> On every box of the cluster</label>"#
        } else {
            ""
        };
        for (name, called) in door::KEYS {
            let hidden = format!(r#"<input type="hidden" name="name" value="{name}">"#);
            let is_held = held.iter().any(|one| one == name);
            let (mark, how, button) = if is_held {
                (icon("yes", "ok"), "The box has it. It is not shown again.", "Replace")
            } else {
                (icon("key", ""), "The box has none", "Keep")
            };
            let mut rows = row(&mark, &format!("The {called} key"), how, "");
            rows += &format!(
                r#"<li><form class="row" method="post" action="/secrets/keep">{hidden}<span class="text"><input type="password" name="value" required autocomplete="off" aria-label="The {} key">{everywhere}</span><button class="btn main">{button}</button></form></li>"#,
                esc(called)
            );
            if is_held {
                let forget = format!(
                    r#"<form method="post" action="/secrets/forget" data-sure="Forget the {} key?" data-lost="Jobs that are handed it will be without{}.">{hidden}<button class="btn">Forget</button></form>"#,
                    esc(called),
                    if together { ", on every box of the cluster" } else { "" }
                );
                rows += &row(&icon("no", ""), "Forget it", "", &forget);
            }
            body += &group(called, &rows, "");
        }
        body +=
            r#"<p class="hint">A key is handed to the jobs you choose, on each job's page, and to nothing else.</p>"#;
        Ok(Answer::page(200, self.page(who, "/secrets", "Secrets", &body)))
    }

    pub(super) fn assistant(&self, who: &Account, on: bool) -> Result<Answer, String> {
        let ask = |request: &Request, limit| self.door.ask_within(request, limit);
        let done = if on {
            crate::assistant::turn_on(&ask, None).map(|_| ())
        } else {
            crate::assistant::turn_off(&ask)
        };
        match done {
            Ok(()) => Ok(Answer::go_to("/secrets")),
            Err(why) => self.secrets(who, &why),
        }
    }

    pub(super) fn keep_secret(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let name = asked.typed("name").to_string();
        let forget = asked.path == "/secrets/forget";
        let value = Secret::new(asked.typed("value").into());
        let request = if forget {
            Request::RemoveKey { name: name.clone() }
        } else {
            Request::SetKey {
                name: name.clone(),
                value: value.clone(),
            }
        };
        if let Err(why) = self.keys_held(&request) {
            return self.secrets(who, &why);
        }
        // a key is taken back from every box; it is given to every box when
        // the Owner left that ticked
        let others = if !self.boxes.in_a_cluster() {
            Vec::new()
        } else if forget {
            self.boxes.share_key(&name, None)
        } else if asked.form.contains_key("everywhere") {
            self.boxes.share_key(&name, Some(&value))
        } else {
            Vec::new()
        };
        if others.is_empty() {
            return Ok(Answer::go_to("/secrets"));
        }
        let what = if forget {
            "It is forgotten here, and not on"
        } else {
            "This box has it, and these do not"
        };
        self.secrets(who, &format!("{what}: {}", others.join("; ")))
    }
}
