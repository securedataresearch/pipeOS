//! A person's own page, and the Owners' page of who may sign in.

use door::{Account, Request, Response, Role};

use super::help::Warning;
use super::html::{
    Look, button, buttons, choice, esc, field, form, form_of, group, hidden, icon, labelled_button, option, press,
    problem, row, select, small_form,
};
use super::http::{Answer, Asked};
use super::pages::{NEW_PASSWORD, PASSWORD_HINT, moment, not_now, secret};
use super::setup::code_page;
use super::signing_in::too_many;
use super::{Accounts, Web};
use crate::asks::NOT_AN_ANSWER;

impl Web {
    pub(super) fn me(&self, who: &Account, why: &str) -> Answer {
        let fields = field(
            "Password now",
            "now",
            "password",
            "",
            r#"autocomplete="current-password""#,
        ) + &field("New password", "password", "password", "", NEW_PASSWORD);
        let inside = problem(why, Warning::SignInRefused) + &group("Change your password", &fields, PASSWORD_HINT);
        let body = group("", &row(&icon("person", ""), &who.name, role_name(who.role), ""), "")
            + &form("/me/password", &inside, "Change it")
            + &form_of("/sign-out", "", &buttons(&button(Look::Soft, "Sign out")));
        Answer::page(200, self.page(who, "/me", "You", &body))
    }

    pub(super) fn my_password(&self, who: &Account, asked: &Asked) -> Answer {
        let check = Request::SignIn {
            name: who.name.clone(),
            password: secret(asked, "now"),
            from: asked.from,
        };
        match self.ask_with_password(&check) {
            Ok(_) => {}
            Err(None) => return too_many(),
            Err(Some(why)) if why.contains("try again in") => return self.me(who, &why),
            Err(Some(_)) => return self.me(who, "that is not your password now"),
        }
        let change = Request::SetPassword {
            name: who.name.clone(),
            password: secret(asked, "password"),
        };
        let changed = match self.ask(&change) {
            Ok(Response::Accounts { accounts, .. }) => accounts.into_iter().find(|account| account.name == who.name),
            Ok(_) => None,
            Err(why) => return self.me(who, &why),
        };
        // signed out everywhere by the change, and in again here
        match changed {
            Some(account) => self.signed_in(&account, Answer::go_to("/me")),
            None => Answer::go_to("/sign-in"),
        }
    }

    pub(super) fn users(&self, who: &Account, accounts: &Accounts, why: &str) -> Answer {
        let (mut people, mut names, mut made_here) = (String::new(), String::new(), String::new());
        let members = self.boxes.members();
        let others = members.len() > 1;
        for account in &accounts.people {
            let name = esc(&account.name);
            let remove = press(
                "/users/remove",
                &format!(
                    r#" data-sure="Remove {name}?" data-lost="They are signed out at once and cannot sign in again.""#
                ),
                &hidden("name", &account.name),
                &labelled_button(Look::Soft, &format!("Remove {}", account.name), "Remove"),
            );
            let mut second = role_name(account.role).to_string();
            let mut end = remove;
            let box_name = |id: &String| {
                let found = members.iter().find(|one| one.id == *id);
                found.map_or("a box that is gone", |one| one.name.as_str())
            };
            if let Some(from) = &account.from {
                second += &format!(". Copied here from {}, and changed there", box_name(from));
            } else if others {
                let copy = |to: &str, more: &str, also: &str, words: &str| {
                    let sent = hidden("name", &account.name) + also;
                    press(&format!("/users/{to}"), more, &sent, &button(Look::Soft, words))
                };
                if account.copied_to.is_empty() {
                    end = copy("copy", "", &hidden("every", "on"), "Copy to every box") + &end;
                } else {
                    let on: Vec<&str> = account.copied_to.iter().map(box_name).collect();
                    second += &format!(". Also on {}", on.join(", "));
                    let sure = format!(
                        r#" data-sure="Take {name} off the other boxes?" data-lost="They can still sign in on this one.""#
                    );
                    end = copy("copy", "", &hidden("again", "on"), "Copy again")
                        + &copy("uncopy", &sure, "", "Take off the others")
                        + &end;
                }
            }
            people += &row(&icon("person", ""), &account.name, &second, &end);
            names += &option(None, &account.name);
            if account.from.is_none() {
                made_here += &option(None, &account.name);
            }
        }
        let roles = option(Some("viewer"), "Viewer: sees how the box is")
            + &option(Some("reviewer"), "Reviewer: also approves results")
            + &option(Some("owner"), "Owner: everything");
        let roles = select("Role", "role", &roles);
        let add = field("Name", "name", "text", "", r#"autocomplete="off" maxlength="200""#)
            + &field("Password", "password", "password", "", NEW_PASSWORD)
            + &roles;
        let change = select("Who", "name", &names) + &roles;
        let new_code = press("/users/recovery-code", "", "", &button(Look::Soft, "Make a new code"));
        let mut code = row(
            &icon("key", ""),
            "Recovery code",
            "A new one ends the old one here. Backups already made open with the old one",
            &new_code,
        );
        for at in accounts.recovered.iter().rev() {
            code += &row(&icon("clock", ""), "The code was used", &moment(*at), "");
        }
        let chosen = if others && !made_here.is_empty() {
            let boxes: String = members
                .iter()
                .filter(|one| !one.is_this)
                .map(|one| choice("checkbox", &one.id, "", &one.name, ""))
                .collect();
            let rows = select("Who", "name", &made_here) + &boxes;
            let hint = "Tick the boxes they are to sign in on. Nothing is copied until you press Copy.";
            small_form(
                "/users/copy",
                &group("Copy someone to chosen boxes", &rows, hint),
                "Copy",
            )
        } else {
            String::new()
        };
        let body = problem(why, Warning::UsersRefused)
            + &group(
                "People",
                &people,
                if others {
                    "Two Owners at most, and always one. Someone who is copied to a box can sign in there when pipeos.local moves to it. Copy them again after a change to their password or role."
                } else {
                    "Two Owners at most, and always one."
                },
            )
            + &chosen
            + &small_form(
                "/users/add",
                &group(
                    "Add someone",
                    &add,
                    "A password has 12 characters or more. Four ordinary words work well.",
                ),
                "Add",
            )
            + &small_form(
                "/users/role",
                &group("Change a role", &change, "It holds at once, and they are signed out."),
                "Change",
            )
            + &group("If every Owner forgets their password", &code, "");
        Answer::page(200, self.page(who, "/users", "Users", &body))
    }

    /// Asks for a change to the accounts. Whoever's it is, is signed out by it.
    pub(super) fn change_users(
        &self,
        who: &Account,
        accounts: &Accounts,
        change: Result<Request, String>,
    ) -> Result<Answer, String> {
        match change.and_then(|request| self.ask(&request)) {
            Ok(_) => Ok(Answer::go_to("/users")),
            Err(why) => Ok(self.users(who, accounts, &why)),
        }
    }

    /// Copies someone to the boxes an Owner chose, or takes their copies
    /// away from all that have one.
    pub(super) fn copy_user(&self, who: &Account, accounts: &Accounts, asked: &Asked) -> Answer {
        let (name, take_away) = (asked.typed("name"), asked.path == "/users/uncopy");
        let Some(account) = accounts.people.iter().find(|one| one.name == name) else {
            return self.users(who, accounts, "there is no account with that name");
        };
        if account.from.is_some() {
            return self.users(who, accounts, "that account is copied from the box it was made on");
        }
        let chosen: Vec<String> = if take_away || asked.form.contains_key("again") {
            account.copied_to.clone()
        } else {
            let every = asked.form.contains_key("every");
            let others = self.boxes.members().into_iter().filter(|one| !one.is_this);
            others
                .filter(|one| every || asked.form.contains_key(&one.id))
                .map(|one| one.id)
                .collect()
        };
        if chosen.is_empty() {
            return self.users(who, accounts, "tick a box to copy them to");
        }
        let (to, failed) = self.boxes.copy_account(name, &account.copied_to, &chosen, take_away);
        let noted = self.ask(&Request::SetCopies { name: name.into(), to });
        match (noted, failed.is_empty()) {
            (Err(why), _) => self.users(who, accounts, &why),
            (Ok(_), true) => Answer::go_to("/users"),
            (Ok(_), false) => match self.accounts() {
                Ok(now) => self.users(who, &now, &format!("not on every box: {}", failed.join("; "))),
                Err(why) => not_now(&why),
            },
        }
    }

    /// `then` is "setup" from the first page, where setup is still open.
    pub(super) fn new_code(&self, then: &str) -> Result<Answer, String> {
        let then = ["setup", "home"]
            .into_iter()
            .find(|one| *one == then)
            .unwrap_or("users");
        match self.ask(&Request::NewRecoveryCode {})? {
            Response::RecoveryCode { code } => Ok(code_page(&code, then, None)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => "Owner",
        Role::Reviewer => "Reviewer",
        Role::Viewer => "Viewer",
    }
}
