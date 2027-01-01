//! The pages of setup: the box's name, its first Owner, the recovery code, and the last screen.

use door::{Request, Response, Secret};

use super::Web;
use super::help::Warning;
use super::html::{
    Look, alone, buttons, code_words, field, form, group, hero, hidden, hint_line, icon, link_button, picture, problem,
    row, text_link,
};
use super::http::{Answer, Asked};
use super::pages::{NEW_PASSWORD, PASSWORD_HINT, secret};
use crate::asks::NOT_AN_ANSWER;

impl Web {
    /// Whether this machine was started over the network and has no disk
    /// (#715).
    pub(super) fn has_no_disk(&self) -> bool {
        matches!(self.ask(&Request::NoDisk {}), Ok(Response::NoDisk { none: true }))
    }

    /// What a machine with no disk shows until an Owner of a cluster has
    /// accepted it: what it is, and the digits to compare. Nobody names it
    /// or becomes its Owner here.
    pub(super) fn waits_to_be_accepted(&self) -> Answer {
        let body = hero(
            &icon("box", "big"),
            "This machine has no disk",
            "It runs pipeOS in its memory, started by a box of a cluster, and keeps nothing when it stops.",
        ) + &self.digits_here()
            + &hint_line(
                "It is used once an Owner has accepted it, on the Cluster page of a box that has a disk. It asks \
                 again each time it starts.",
            )
            + &super::trust::link();
        Answer::page(200, alone("This machine has no disk", None, &body))
    }

    pub(super) fn setup_name(&self, why: &str) -> Answer {
        let name = field(
            "Name",
            "name",
            "text",
            &self.box_name().unwrap_or_default(),
            r#"autocapitalize="none" spellcheck="false" maxlength="63" autofocus"#,
        );
        let hint = "Small letters, numbers and dashes. A box named desk is at desk.local";
        let inside = problem(why, Warning::SetupRefused) + &group("", &name, hint);
        let body = hero(
            &icon("box", "big"),
            "Name this box",
            "People reach it by this name on your network.",
        ) + &self.digits_here()
            + &form("/setup/name", &inside, "Continue")
            + &hint_line(&text_link("/setup/back", "Bring this box back from a backup instead"))
            + &super::trust::link()
            + &super::starting::which(super::starting::serial(&self.door).as_deref());
        Answer::page(200, alone("Set up this box", Some((1, STEPS)), &body))
    }

    pub(super) fn give_name(&self, asked: &Asked) -> Result<Answer, String> {
        let name = asked.typed("name").trim().to_lowercase();
        if let Err(why) = self.ask(&Request::SetName { name }) {
            return Ok(self.setup_name(&why));
        }
        // the name's own certificate, so that the new address works at once
        self.show_certificates()?;
        Ok(Answer::go_to("/setup/you"))
    }

    pub(super) fn claim(&self, asked: &Asked) -> Result<Answer, String> {
        let name = asked.typed("name").trim();
        let request = Request::FirstOwner {
            name: name.into(),
            password: secret(asked, "password"),
        };
        match self.ask(&request) {
            Ok(Response::RecoveryCode { code }) => {
                let accounts = self.accounts()?;
                let account = accounts.people.first().ok_or(NOT_AN_ANSWER)?;
                Ok(self.signed_in(account, code_page(&code, "setup", Some((3, STEPS)))))
            }
            Ok(_) => Err(NOT_AN_ANSWER.into()),
            Err(why) => Ok(setup_you(name, &why)),
        }
    }

    /// Under `heading`, that there is no backup yet and where one is made;
    /// nothing once there has been one.
    pub(super) fn never_backed_up(&self, heading: &str) -> String {
        match self.backups() {
            Ok(found) if found.last.is_none() => group(
                heading,
                &row(
                    &icon("down", ""),
                    "Back this box up",
                    "It has no backup yet. You need a USB drive of 8 GB or more",
                    &link_button(Look::Soft, "/backup", "Back up"),
                ),
                "",
            ),
            _ => String::new(),
        }
    }

    /// The last screen of setup.
    pub(super) fn ready(&self) -> Result<Answer, String> {
        let name = self.name_or_default();
        let (well, text) = match self.health() {
            Ok(()) => (true, "Health check passed.".to_string()),
            Err(why) => (false, why),
        };
        let does = row(
            &icon("yes", "ok"),
            "It runs your office’s routine jobs",
            "Each result waits until a person approves it",
            "",
        );
        let never: String = [
            ("It never changes files on your server", ""),
            (
                "It never publishes a result nobody approved",
                "Unless you trust that job",
            ),
            ("It never installs a new version by itself", "An Owner presses Install"),
        ]
        .iter()
        .map(|(what, second)| row(&icon("no", ""), what, second, ""))
        .collect();
        let (leaves, _) = self.what_leaves("What leaves it", false)?;
        let body = hero(&picture(well), &format!("{name} is ready"), &text)
            + &self.never_backed_up("Still to do")
            + &group("What it does", &does, &format!("Its address is {name}.local"))
            + &group("What it never does", &never, "")
            + &leaves
            + &buttons(&link_button(Look::Big, "/", "Open the first screen"))
            + &hint_line(&text_link("/help", "Help with the box"));
        Ok(Answer::page(200, alone("Set up this box", Some((STEPS, STEPS)), &body)))
    }
}

const STEPS: usize = 4;

pub(super) fn setup_you(name: &str, why: &str) -> Answer {
    let fields = field(
        "Your name",
        "name",
        "text",
        name,
        r#"autocomplete="username" maxlength="200" autofocus"#,
    ) + &field("Password", "password", "password", "", NEW_PASSWORD);
    let body = hero(
        &icon("person", "big"),
        "Make your sign-in",
        "You are this box’s Owner. Add a second Owner later, so it does not depend on one person.",
    ) + &form(
        "/setup/you",
        &(problem(why, Warning::SetupRefused) + &group("", &fields, PASSWORD_HINT)),
        "Continue",
    );
    Answer::page(200, alone("Set up this box", Some((2, STEPS)), &body))
}

/// The code, this once. `then` is where the press that confirms it leads.
pub(super) fn code_page(code: &Secret, then: &str, step: Option<(usize, usize)>) -> Answer {
    let inside = hidden("then", then) + &hint_line("It is not shown again. Keep it away from the box.");
    let body = hero(
        &icon("key", "big"),
        "Keep this code",
        "The only way in if every Owner forgets their password. Nobody else has it, including us. Print this page, or write the 24 words down in their order.",
    ) + &code_words(code.text())
        + &form("/recovery-code/kept", &inside, "I have written it down")
        + &hint_line(&text_link("/help/one?page=recovery-code", "What the code is for"));
    Answer::page(200, alone("Keep this code", step, &body))
}
