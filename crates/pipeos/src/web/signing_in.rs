//! Signing in, and getting back in with the recovery code.

use door::{Request, Response};

use super::Web;
use super::help::Warning;
use super::html::{Look, alone, buttons, field, form, group, hero, icon, link_button, problem, row};
use super::http::{Answer, Asked};
use super::pages::{NEW_PASSWORD, PASSWORD_HINT, code_field, secret, sorry};
use crate::asks::NOT_AN_ANSWER;

impl Web {
    pub(super) fn sign_in_page(&self, text: &str, name: &str, why: &str) -> Answer {
        let fields = field("Name", "name", "text", name, r#"autocomplete="username" autofocus"#)
            + &field(
                "Password",
                "password",
                "password",
                "",
                r#"autocomplete="current-password""#,
            );
        // whoever is refused is told the same, so that it says of no name
        // whether there is an account, here or elsewhere
        let elsewhere = if why.is_empty() {
            String::new()
        } else {
            self.other_boxes()
        };
        let body = hero(&icon("box", "big"), &self.name_or_default(), text)
            + &form(
                "/sign-in",
                &(problem(why, Warning::SignInRefused) + &group("", &fields, "")),
                "Sign in",
            )
            + &elsewhere
            + &buttons(&link_button(Look::Flat, "/recover", "Use the recovery code"))
            + &super::trust::link();
        Answer::page(200, alone("Sign in", None, &body))
    }

    /// In a cluster, a link to sign in on each other box that is up.
    fn other_boxes(&self) -> String {
        let rows: String = self
            .boxes
            .members()
            .iter()
            .filter(|one| !one.is_this && one.up)
            .map(|one| {
                let end = link_button(Look::Soft, &format!("https://{}.local/sign-in", one.name), "Open");
                row(&icon("box", ""), &one.name, "", &end)
            })
            .collect();
        if rows.is_empty() {
            return rows;
        }
        group(
            "If you signed in here before, your account may be on one of these boxes",
            &rows,
            "",
        )
    }

    pub(super) fn sign_in(&self, asked: &Asked) -> Result<Answer, String> {
        let request = Request::SignIn {
            name: asked.typed("name").into(),
            password: secret(asked, "password"),
            from: asked.from,
        };
        match self.ask_with_password(&request) {
            Ok(Response::SignedIn { account }) => Ok(self.signed_in(&account, Answer::go_to("/"))),
            Ok(_) => Err(NOT_AN_ANSWER.into()),
            Err(None) => Ok(too_many()),
            Err(Some(why)) => Ok(self.sign_in_page("Sign in to this box.", asked.typed("name"), &why)),
        }
    }

    pub(super) fn recover(&self, asked: &Asked) -> Answer {
        let name = asked.typed("name");
        let request = Request::Recover {
            code: secret(asked, "code"),
            name: name.into(),
            password: secret(asked, "password"),
        };
        match self.ask_with_password(&request) {
            Ok(_) => {}
            Err(None) => return too_many(),
            Err(Some(why)) => return recover_page(name, &why),
        }
        self.sign_in_page("Your password is changed. Sign in with the new one.", name, "")
    }
}

pub(super) fn recover_page(name: &str, why: &str) -> Answer {
    let fields = code_field("autofocus")
        + &field("Your name", "name", "text", name, r#"autocomplete="username""#)
        + &field("New password", "password", "password", "", NEW_PASSWORD);
    let body = hero(
        &icon("key", "big"),
        "Use the recovery code",
        "It gives an Owner a new password. Every Owner sees that it was used.",
    ) + &form(
        "/recover",
        &(problem(why, Warning::SignInRefused) + &group("", &fields, PASSWORD_HINT)),
        "Change my password",
    );
    Answer::page(200, alone("Use the recovery code", None, &body))
}

pub(super) fn too_many() -> Answer {
    sorry(429, "Many people are signing in at once. Try again in a moment.")
}
