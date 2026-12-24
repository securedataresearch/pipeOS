//! The pages themselves. Whether someone may open one was settled before
//! (`routes.rs`).

use door::{Account, Request, Response, Role, Secret};

use super::help::{self, Warning};
use super::html::{Holder, On, alone, esc, field, group, icon, is_owner, page, picture, problem, row, warning_row};
use super::http::{Answer, Asked};
use super::{Accounts, Web, held, notices};
use crate::asks::NOT_AN_ANSWER;

/// A page that says why there is no other.
pub fn sorry(status: u16, why: &str) -> Answer {
    let body = hero("", "That did not work", why)
        + &help::line(Warning::Refused)
        + r#"<div class="go"><a class="btn" href="/">Back to the first page</a></div>"#;
    Answer::page(status, alone("That did not work", None, &body))
}

/// The same when the box itself could not do its part. Why is for the log:
/// whoever reads the page may be anyone.
pub fn not_now(why: &str) -> Answer {
    eprintln!("pipeos: a page was not shown: {why}");
    sorry(503, "The box could not do that just now. Try again in a moment.")
}

/// The files every page uses, which are in this program.
pub fn file(path: &str) -> Option<Answer> {
    let (kind, body): (_, &[u8]) = match path {
        "/box.css" => ("text/css", include_bytes!("look/box.css")),
        "/box.js" => ("text/javascript", include_bytes!("look/box.js")),
        "/cantarell-400.woff2" => ("font/woff2", include_bytes!("look/cantarell-400.woff2")),
        "/cantarell-700.woff2" => ("font/woff2", include_bytes!("look/cantarell-700.woff2")),
        _ => return None,
    };
    Some(Answer::file(kind, body.to_vec()).with("Cache-Control", "max-age=300".into()))
}

/// The same on a page that has its title already.
pub(super) fn verdict(picture: &str, title: &str, text: &str) -> String {
    format!(
        r#"<section class="hero">{picture}<h2>{}</h2><p class="quiet">{}</p></section>"#,
        esc(title),
        esc(text)
    )
}

pub(super) fn hero(picture: &str, title: &str, text: &str) -> String {
    format!(
        r#"<section class="hero">{picture}<h1 class="t">{}</h1><p class="quiet">{}</p></section>"#,
        esc(title),
        esc(text)
    )
}

/// What is typed, and the page's main button.
pub(super) fn form(to: &str, inside: &str, button: &str) -> String {
    form_with("btn main pill", to, inside, button)
}

/// The same with a quiet button, where a page has more than one form.
pub(super) fn small_form(to: &str, inside: &str, button: &str) -> String {
    form_with("btn", to, inside, button)
}

fn form_with(class: &str, to: &str, inside: &str, button: &str) -> String {
    format!(
        r#"<form method="post" action="{to}" class="form">{inside}<div class="go"><button class="{class}">{button}</button></div></form>"#
    )
}

const PASSWORD_HINT: &str = "12 characters or more. Four ordinary words work well.";
const NEW_PASSWORD: &str = r#"autocomplete="new-password" minlength="12""#;
const STEPS: usize = 4;

impl Web {
    pub(super) fn open_page(&self, asked: &Asked, who: Option<&Account>, accounts: &Accounts) -> Answer {
        let done = match (asked.method.as_str(), asked.path.as_str(), who) {
            ("GET", "/setup", _) => Ok(self.setup_name("")),
            ("POST", "/setup/name", _) => self.give_name(asked),
            ("GET", "/setup/you", _) => Ok(setup_you("", "")),
            ("POST", "/setup/you", _) => self.claim(asked),
            ("GET", "/setup/back", _) => Ok(self.setup_back("")),
            ("POST", "/setup/back", _) => Ok(self.bring_back(asked)),
            ("GET", "/sign-in", Some(_)) => Ok(Answer::go_to("/")),
            ("GET", "/sign-in", None) => Ok(self.sign_in_page("Sign in to this box.", "", "")),
            ("POST", "/sign-in", _) => self.sign_in(asked),
            ("GET", "/recover", _) => Ok(recover_page("", "")),
            ("POST", "/recover", _) => Ok(self.recover(asked)),
            ("GET", "/", Some(who)) => Ok(self.home(who, accounts, "")),
            ("GET", "/notices", Some(who)) => self.notices_page(who),
            ("POST", "/notices/seen", Some(who)) => self.seen(who, asked),
            ("GET", "/help", Some(who)) => Ok(self.help(who)),
            ("GET", "/help/one", _) => Ok(self.help_page(asked, who)),
            ("GET", "/help/print", Some(_)) => Ok(help::handout(asked, &self.box_name().unwrap_or_default())),
            ("POST", "/team/ask", Some(who)) => {
                let ask = Request::AskTeam {
                    text: asked.typed("text").into(),
                    repository: asked.typed("repository").trim().into(),
                    branch: asked.typed("branch").trim().into(),
                    person_merges: asked.typed("person") == "on",
                    by: who.name.clone(),
                };
                Ok(match self.ask(&ask) {
                    Ok(_) => Answer::go_to("/"),
                    Err(why) => self.home(who, accounts, &why),
                })
            }
            ("GET", "/cluster", Some(who)) => Ok(self.cluster(who, "")),
            ("GET", "/cluster/now", Some(who)) => Ok(Answer::page(200, self.cluster_now(who))),
            ("POST", "/cluster/accept", Some(who)) => Ok(self.accept_boxes(who, asked)),
            ("POST", "/cluster/rename", Some(who)) => {
                let name = asked.typed("name").trim().to_lowercase();
                Ok(self.cluster_changed(who, self.boxes.rename(asked.typed("id"), &name)))
            }
            ("POST", "/cluster/remove", Some(who)) => Ok(match self.boxes.remove(asked.typed("id")) {
                // what it had is what there is to see to now
                Ok(()) => Answer::go_to("/cluster/removed"),
                Err(why) => self.cluster(who, &why),
            }),
            ("GET", "/cluster/removed", Some(who)) => self.removed(who),
            ("POST", "/cluster/removed/done", Some(_)) => self
                .boxes
                .taken_out_done(asked.typed("id"))
                .map(|()| Answer::go_to("/cluster/removed")),
            ("POST", "/cluster/left", Some(_)) => self.ask(&Request::LeftSeen {}).map(|_| Answer::go_to("/")),
            ("POST", "/cluster/team", Some(who)) => Ok(self.cluster_changed(who, self.boxes.make_team())),
            ("POST", "/cluster/role", Some(who)) => {
                let role = cluster::Role::named(asked.typed("role"));
                Ok(self.cluster_changed(who, self.boxes.give_role(asked.typed("id"), role)))
            }
            ("POST", "/cluster/count", Some(who)) => {
                let limit = asked.typed("below").parse().unwrap_or(0);
                let begun = self.boxes.begin_count(limit).map(|_| ());
                Ok(self.cluster_changed(who, begun))
            }
            ("POST", "/cluster/count/stop", Some(who)) => {
                self.boxes.stop_count();
                Ok(self.cluster_changed(who, Ok(())))
            }
            ("GET", "/jobs", Some(who)) => self.jobs(who, ""),
            ("GET", "/jobs/one", Some(who)) => match asked.typed("request") {
                "" => self.one_job(who, asked.typed("job"), ""),
                id => self.job_from_request(who, id),
            },
            ("POST", "/jobs/save", Some(who)) => self.save_job(who, asked),
            ("POST", "/jobs/run", Some(who)) => self.run_job(who, asked.typed("job")),
            ("POST", "/jobs/trust", Some(who)) => self.trust_job(who, asked),
            ("POST", "/jobs/to-files", Some(who)) => self.job_to_files(who, asked),
            ("POST", "/jobs/allow", Some(who)) => self.allow_site(who, asked),
            ("POST", "/jobs/not-now", Some(_)) => Ok(self.not_now(asked)),
            ("POST", "/jobs/forget", Some(who)) => self.forget_site(who, asked),
            ("POST", "/jobs/remove", Some(who)) => self.remove_job(who, asked.typed("job")),
            ("GET", "/jobs/write", Some(who)) => self.write_form(who, None, ""),
            ("POST", "/jobs/write", Some(who)) => self.write_job(who, asked),
            ("POST", "/jobs/look", Some(who)) => self.look_at_job(who, asked),
            ("GET", "/jobs/draft", Some(who)) => self.draft_page(who, ""),
            ("GET", "/jobs/draft/now", Some(_)) => self.draft_part(),
            ("GET", "/jobs/draft/file", Some(who)) => self.draft_file(who, asked),
            ("POST", "/jobs/draft/send" | "/jobs/draft/allow" | "/jobs/draft/add" | "/jobs/draft/drop", Some(who)) => {
                self.draft_pressed(who, asked)
            }
            ("GET", "/requests", Some(who)) => self.requests(who, ""),
            ("POST", "/requests/ask", Some(who)) => self.ask_for_job(who, asked),
            ("POST", "/requests/answer", Some(who)) => self.answer_request(who, asked),
            ("GET", "/results", Some(who)) => self.results(who, ""),
            ("GET", "/results/file", Some(who)) => self.result_file(who, "published", asked),
            ("GET", "/results/waiting", Some(who)) => self.result_file(who, "held", asked),
            ("POST", "/results/approve" | "/results/reject", Some(who)) => self.decide(who, asked),
            ("GET", "/results/old", Some(who)) => self.old_results(who, ""),
            ("POST", "/results/clear", Some(who)) => self.clear_results(who, asked),
            ("GET", "/files", Some(who)) => self.files(who, ""),
            ("GET", "/files/one", Some(who)) => self.one_file(who, asked),
            ("POST", "/files/put", Some(who)) => self.put_file(who, asked),
            ("POST", "/files/delete", Some(who)) => self.delete_file(who, asked.typed("name")),
            ("POST", "/files/back", Some(who)) => self.file_back(who, asked.typed("was")),
            ("POST", "/jobs/kept", Some(who)) => self.keep_job(who, asked),
            ("GET", "/secrets", Some(who)) => self.secrets(who, ""),
            ("GET", "/usage", Some(who)) => self.usage(who),
            ("POST", "/secrets/keep" | "/secrets/forget", Some(who)) => self.keep_secret(who, asked),
            ("POST", "/secrets/pipe", Some(who)) => self.sign_in_to_pipe(who, asked),
            ("POST", "/secrets/assistant", Some(who)) => self.fetch(who, door::Program::Claude, true),
            ("POST", "/secrets/assistant/off", Some(who)) => self.fetch(who, door::Program::Claude, false),
            ("POST", "/secrets/board", Some(who)) => self.fetch(who, door::Program::Pipe, true),
            ("POST", "/secrets/board/off", Some(who)) => self.fetch(who, door::Program::Pipe, false),
            ("POST", "/secrets/tools" | "/secrets/tools/off", Some(who)) => {
                let ask = |request: &Request, limit| self.door.ask_within(request, limit);
                let done = if asked.path == "/secrets/tools" {
                    crate::fetched::tools_on(&ask, None).map(drop)
                } else {
                    crate::fetched::tools_off(&ask)
                };
                match done {
                    Ok(()) => Ok(Answer::go_to("/secrets")),
                    Err(why) => self.secrets(who, &why),
                }
            }
            ("POST", "/secrets/remote" | "/secrets/remote/off", Some(who)) => self.set_remote(who, asked),
            ("POST", "/secrets/resident" | "/secrets/resident/off", Some(who)) => {
                let on = asked.path == "/secrets/resident";
                match self.ask(&Request::SetResidentManages { on }) {
                    Ok(_) => Ok(Answer::go_to("/secrets")),
                    Err(why) => self.secrets(who, &why),
                }
            }
            ("GET", "/backup", Some(who)) => self.backup(who, ""),
            ("POST", "/backup/now", Some(who)) => self.back_up(who, asked.typed("drive")),
            ("POST", "/backup/time", Some(who)) => self.set_backup_time(who, asked),
            ("GET", "/leaving", Some(who)) => self.leaving(who),
            ("GET", "/updates", Some(who)) => self.updates(who, ""),
            ("GET", "/updates/back", Some(who)) => self.before_going_back(who),
            ("POST", "/updates/back", Some(who)) => self.go_back(who, asked.typed("version")),
            ("GET", "/updates/back-everywhere", Some(who)) => self.before_going_back_everywhere(who),
            ("POST", "/updates/back-everywhere", Some(who)) => {
                self.go_back_everywhere(who, asked.typed("boxes"), asked.typed("version"))
            }
            ("POST", "/updates/clock", Some(who)) => self.set_clock(who, asked.typed("seconds")),
            ("GET", "/updates/now", Some(who)) => {
                let now = self.installing_now(is_owner(who)).unwrap_or_default();
                Ok(Answer::page(200, now))
            }
            ("POST", "/updates/look", Some(who)) => self.look_now(who),
            ("POST", "/updates/install", Some(_)) => Ok(self.install()),
            ("POST", "/updates/everywhere", Some(_)) => self.install_everywhere(),
            ("POST", "/updates/anyway", Some(_)) => Ok(self.install_anyway()),
            ("POST", "/updates/not-now", Some(_)) => Ok(self.do_not_install()),
            ("GET", "/me", Some(who)) => Ok(self.me(who, "")),
            ("POST", "/me/password", Some(who)) => Ok(self.my_password(who, asked)),
            ("POST", "/sign-out", Some(_)) => {
                held(&self.sessions).end(asked.cookie(super::COOKIE).unwrap_or_default());
                Ok(Answer::go_to("/sign-in"))
            }
            ("POST", "/recovery-code/kept", Some(_)) => self.ask(&Request::RecoveryCodeKept {}).map(|_| {
                let then = match asked.typed("then") {
                    "setup" => "/setup/done",
                    "home" => "/",
                    _ => "/users",
                };
                Answer::go_to(then)
            }),
            // setup is not finished until an Owner has said they have the code
            ("GET", "/setup/done", Some(_)) if !accounts.code_kept => Ok(Answer::go_to("/")),
            ("GET", "/setup/done", Some(_)) => self.ready(),
            ("GET", "/users", Some(who)) => Ok(self.users(who, accounts, "")),
            ("POST", "/users/add", Some(who)) => {
                let add = role(asked.typed("role")).map(|role| Request::AddAccount {
                    name: asked.typed("name").into(),
                    role,
                    password: secret(asked, "password"),
                });
                self.change_users(who, accounts, add)
            }
            ("POST", "/users/role", Some(who)) => {
                let set = role(asked.typed("role")).map(|role| Request::SetRole {
                    name: asked.typed("name").into(),
                    role,
                });
                self.change_users(who, accounts, set)
            }
            ("POST", "/users/remove", Some(who)) => {
                let name: String = asked.typed("name").into();
                let copied = accounts
                    .people
                    .iter()
                    .any(|one| one.name == name && !one.copied_to.is_empty());
                let remove = if copied {
                    Err("they are on other boxes too: take them off those first".into())
                } else {
                    Ok(Request::RemoveAccount { name })
                };
                self.change_users(who, accounts, remove)
            }
            ("POST", "/users/copy" | "/users/uncopy", Some(who)) => Ok(self.copy_user(who, accounts, asked)),
            ("POST", "/users/recovery-code", Some(_)) => self.new_code(asked.typed("then")),
            _ => Ok(sorry(404, "There is no such page.")),
        };
        done.unwrap_or_else(|why| not_now(&why))
    }

    pub(super) fn page(&self, who: &Account, at: &str, title: &str, body: &str) -> String {
        let in_a_cluster = self.boxes.in_a_cluster();
        let holder = self
            .boxes
            .members()
            .into_iter()
            .find(|one| in_a_cluster && one.has_name);
        let role = self
            .boxes
            .members()
            .into_iter()
            .find(|one| one.is_this)
            .and_then(|one| one.role);
        let on = On {
            box_name: &self.name_or_default(),
            in_a_cluster,
            role: role.filter(|_| in_a_cluster).map(cluster::Role::called),
            holder: holder.map(|one| {
                if one.is_this {
                    Holder::ThisBox
                } else {
                    Holder::Another(one.name)
                }
            }),
        };
        page(&on, who, at, title, body)
    }

    pub(super) fn name_or_default(&self) -> String {
        self.box_name().unwrap_or_else(|| "pipeos".into())
    }

    // ---- setup

    fn setup_name(&self, why: &str) -> Answer {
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
            + r#"<p class="hint"><a href="/setup/back">Bring this box back from a backup instead</a></p>"#
            + super::trust::LINK
            + &super::starting::which(super::starting::serial(&self.door).as_deref());
        Answer::page(200, alone("Set up this box", Some((1, STEPS)), &body))
    }

    fn give_name(&self, asked: &Asked) -> Result<Answer, String> {
        let name = asked.typed("name").trim().to_lowercase();
        if let Err(why) = self.ask(&Request::SetName { name }) {
            return Ok(self.setup_name(&why));
        }
        // the name's own certificate, so that the new address works at once
        self.show_certificates()?;
        Ok(Answer::go_to("/setup/you"))
    }

    fn claim(&self, asked: &Asked) -> Result<Answer, String> {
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

    /// The last screen of setup.
    fn ready(&self) -> Result<Answer, String> {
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
            + &group("What it does", &does, &format!("Its address is {name}.local"))
            + &group("What it never does", &never, "")
            + &leaves
            + r#"<div class="go"><a class="btn main pill" href="/">Open the first screen</a></div>"#
            + r#"<p class="hint"><a href="/help">Help with the box</a></p>"#;
        Ok(Answer::page(200, alone("Set up this box", Some((STEPS, STEPS)), &body)))
    }

    // ---- signing in

    fn sign_in_page(&self, text: &str, name: &str, why: &str) -> Answer {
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
            + r#"<div class="go"><a class="btn flat" href="/recover">Use the recovery code</a></div>"#
            + super::trust::LINK;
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
                let end = format!(
                    r#"<a class="btn" href="https://{}.local/sign-in">Open</a>"#,
                    esc(&one.name)
                );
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

    fn sign_in(&self, asked: &Asked) -> Result<Answer, String> {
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

    fn recover(&self, asked: &Asked) -> Answer {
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

    // ---- the pages of someone signed in

    /// On the coordinator's box: the one field a person hands the team its
    /// work in, and what was asked before.
    fn team(&self, who: &Account) -> String {
        let Ok(Response::Team {
            role: Some(cluster::Role::Coordinator),
            asked,
        }) = self.ask(&Request::Team {})
        else {
            return String::new();
        };
        let before: String = asked
            .iter()
            .take(5)
            .map(|one| {
                let mut second = format!("{}, for {}", one.by, one.repository);
                if !one.branch.is_empty() {
                    second += &format!(", branch {}", one.branch);
                }
                if one.person_merges {
                    second += ", a person merges";
                }
                second += &format!(", on {}", moment(one.at));
                row(&icon("yes", "ok"), &one.text, &second, "")
            })
            .collect();
        let mut body = String::new();
        if is_owner(who) {
            let last = asked.first().map_or("", |one| one.repository.as_str());
            let branch = asked.first().map_or("", |one| one.branch.as_str());
            let person = if asked.first().is_some_and(|one| one.person_merges) {
                " checked"
            } else {
                ""
            };
            let fields = format!(
                r#"<li><label class="entry"><span>What should the team build?</span><textarea name="text" rows="3" required maxlength="4000"></textarea></label></li><li><label class="entry"><span>Repository at GitHub</span><input type="text" name="repository" required placeholder="owner/name" value="{}" autocapitalize="none" autocomplete="off" spellcheck="false"></label></li><li><label class="entry"><span>Branch, if not the main one</span><input type="text" name="branch" maxlength="100" value="{}" autocapitalize="none" autocomplete="off" spellcheck="false"></label></li><li><label class="row"><input type="checkbox" name="person"{person}><span class="text"><b>A person merges</b><small>The tester says when a piece passed and merges nothing. The team goes on once somebody merged it at GitHub.</small></span></label></li>"#,
                esc(last),
                esc(branch)
            );
            let hint = "Say it as you would to a colleague. This box splits it into pieces of work, and the other boxes write, test and run them. You can read along on the board.";
            body += &small_form(
                "/team/ask",
                &group("Ask the team", &fields, hint),
                "Hand it to the team",
            )
            .replace(r#"class="btn""#, r#"class="btn main pill""#);
        }
        if !before.is_empty() {
            body += &group("Asked before", &before, "");
        }
        body
    }

    pub(super) fn home(&self, who: &Account, accounts: &Accounts, why: &str) -> Answer {
        // why is said to an Owner only: it can name files and disks
        let well = self.health().map_err(|why| {
            if is_owner(who) {
                why
            } else {
                "An Owner of this box can see why".into()
            }
        });
        let mut needs = String::new();
        let mut checks = match &well {
            Ok(()) => row(&icon("yes", "ok"), "Health", "Every check passed", ""),
            Err(why) => warning_row(&icon("no", "bad"), "Health", why, "", Warning::BoxNeedsYou),
        };
        if let Ok(Response::Clock { now, wrong, .. }) = self.ask(&Request::Clock {}) {
            let time = moment(now);
            match wrong {
                None => checks += &row(&icon("yes", "ok"), "Clock", &time, ""),
                Some(why) => {
                    let end = r#"<a class="btn" href="/updates">Set it</a>"#;
                    let end = if is_owner(who) { end } else { "" };
                    needs += &warning_row(
                        &icon("clock", ""),
                        "The clock is wrong",
                        &format!("{time}: {why}"),
                        end,
                        Warning::ClockWrong,
                    );
                }
            }
        }
        checks += &row(&icon("yes", "ok"), "Version", &release::Version::built_as_text(), "");
        let (needed, volume) = self.volume_rows(who);
        needs += &needed;
        checks += &volume;
        if is_owner(who)
            && let Some(last) = accounts.recovered.last()
        {
            needs += &warning_row(
                &icon("key", ""),
                "The recovery code was used",
                &format!("Last on {}", moment(*last)),
                r#"<a class="btn" href="/users">See users</a>"#,
                Warning::CodeUsed,
            );
        }
        if is_owner(who) && !accounts.code_kept {
            needs += &warning_row(
                &icon("key", ""),
                "Nobody has confirmed the recovery code",
                "This is still open. A code is never shown twice: make a new one, and write it down",
                r#"<form method="post" action="/users/recovery-code"><input type="hidden" name="then" value="home"><button class="btn">Make a new code</button></form>"#,
                Warning::CodeNotConfirmed,
            );
        }
        let mut no_backup = false;
        if let Ok(Some(door::BackupRun {
            at, problem: Some(why), ..
        })) = self.backups().map(|found| found.last)
        {
            no_backup = true;
            let end = if is_owner(who) {
                r#"<a class="btn" href="/backup">See backup</a>"#
            } else {
                ""
            };
            needs += &warning_row(
                &icon("down", ""),
                "The last backup did not work",
                &format!("{}: {why}", moment(at)),
                end,
                Warning::BackupFailed,
            );
        }
        let jobs = self.the_jobs();
        if is_owner(who)
            && let Ok((jobs, _)) = &jobs
        {
            needs += &self.asks_of(jobs, "/");
            needs += &notices::waiting_jobs(jobs);
        }
        if is_owner(who) {
            needs += &self.waiting_requests();
        }
        if let Ok((jobs, results)) = &jobs {
            needs += &notices::failed_jobs(who, jobs);
            needs += &notices::full_disk(who, results);
        }
        needs += &self.rejected_update(who);
        if is_owner(who)
            && let Ok(taken) = self.boxes.taken_out()
        {
            for gone in taken {
                needs += &warning_row(
                    &icon("key", ""),
                    &format!("{} was taken out", gone.name),
                    "See which accounts and keys it had, and say when that is seen to",
                    r#"<a class="btn" href="/cluster/removed">See them</a>"#,
                    Warning::BoxTakenOut,
                );
            }
        }
        needs += &self.taken_out(who);
        if self.boxes.has_listened() {
            for gone in self.boxes.members().iter().filter(|one| !one.up) {
                needs += &warning_row(
                    &icon("boxes", ""),
                    &format!("{} is not answering", gone.name),
                    "Is it switched on, and is its cable in?",
                    r#"<a class="btn" href="/cluster">See the cluster</a>"#,
                    Warning::BoxSilent,
                );
            }
        }
        let (title, text) = match &well {
            Ok(()) if needs.is_empty() => ("This box is working", "Nothing needs you."),
            Ok(()) if no_backup => ("Backup failed", "Jobs keep running."),
            Ok(()) => ("This box is working", ""),
            Err(why) => ("This box needs you", why.as_str()),
        };
        let mut body = problem(why, Warning::Refused)
            + &verdict(&picture(well.is_ok() && !no_backup), title, text)
            + &self.answered(who)
            + &self.team(who);
        if !needs.is_empty() {
            body += &group("Needs you", &needs, "");
        }
        body += &self.since_seen(who);
        if is_owner(who) && !self.boxes.in_a_cluster() {
            body += &self.live(who);
        }
        body += &group("Checks", &checks, "");
        body += &Self::all_notices_link();
        Answer::page(200, self.page(who, "/", "Home", &body))
    }

    /// On a box that was taken out of its cluster, such as one that died and
    /// was switched on again after another took its place (#433).
    fn taken_out(&self, who: &Account) -> String {
        let Ok(Response::Cluster { left: true, .. }) = self.ask(&Request::Cluster {}) else {
            return String::new();
        };
        let end = if is_owner(who) {
            r#"<form method="post" action="/cluster/left"><button class="btn">Understood</button></form>"#
        } else {
            ""
        };
        warning_row(
            &icon("boxes", "bad"),
            "This box was taken out of its cluster",
            "It is by itself now. If another box was restored from its backup, switch this one off: both would run the same jobs.",
            end,
            Warning::WasTakenOut,
        )
    }

    fn me(&self, who: &Account, why: &str) -> Answer {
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
            + r#"<form method="post" action="/sign-out" class="go"><button class="btn">Sign out</button></form>"#;
        Answer::page(200, self.page(who, "/me", "You", &body))
    }

    fn my_password(&self, who: &Account, asked: &Asked) -> Answer {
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

    fn users(&self, who: &Account, accounts: &Accounts, why: &str) -> Answer {
        let (mut people, mut names, mut made_here) = (String::new(), String::new(), String::new());
        let members = self.boxes.members();
        let others = members.len() > 1;
        for account in &accounts.people {
            let name = esc(&account.name);
            let remove = format!(
                r#"<form method="post" action="/users/remove" data-sure="Remove {name}?" data-lost="They are signed out at once and cannot sign in again."><input type="hidden" name="name" value="{name}"><button class="btn" aria-label="Remove {name}">Remove</button></form>"#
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
                let press = |to: &str, more: &str, hidden: &str, button: &str| {
                    format!(
                        r#"<form method="post" action="/users/{to}"{more}><input type="hidden" name="name" value="{name}">{hidden}<button class="btn">{button}</button></form>"#
                    )
                };
                if account.copied_to.is_empty() {
                    let every = r#"<input type="hidden" name="every" value="on">"#;
                    end = press("copy", "", every, "Copy to every box") + &end;
                } else {
                    let on: Vec<&str> = account.copied_to.iter().map(box_name).collect();
                    second += &format!(". Also on {}", on.join(", "));
                    let sure = format!(
                        r#" data-sure="Take {name} off the other boxes?" data-lost="They can still sign in on this one.""#
                    );
                    let again = r#"<input type="hidden" name="again" value="on">"#;
                    end = press("copy", "", again, "Copy again")
                        + &press("uncopy", &sure, "", "Take off the others")
                        + &end;
                }
            }
            people += &row(&icon("person", ""), &account.name, &second, &end);
            names += &format!("<option>{name}</option>");
            if account.from.is_none() {
                made_here += &format!("<option>{name}</option>");
            }
        }
        let roles = r#"<li><label class="entry"><span>Role</span><select name="role"><option value="viewer">Viewer: sees how the box is</option><option value="reviewer">Reviewer: also approves results</option><option value="owner">Owner: everything</option></select></label></li>"#;
        let add = field("Name", "name", "text", "", r#"autocomplete="off" maxlength="200""#)
            + &field("Password", "password", "password", "", NEW_PASSWORD)
            + roles;
        let change = format!(
            r#"<li><label class="entry"><span>Who</span><select name="name">{names}</select></label></li>{roles}"#
        );
        let button =
            r#"<form method="post" action="/users/recovery-code"><button class="btn">Make a new code</button></form>"#;
        let mut code = row(&icon("key", ""), "Recovery code", "A new one ends the old one", button);
        for at in accounts.recovered.iter().rev() {
            code += &row(&icon("clock", ""), "The code was used", &moment(*at), "");
        }
        let chosen = if others && !made_here.is_empty() {
            let boxes: String = members
                .iter()
                .filter(|one| !one.is_this)
                .map(|one| {
                    format!(
                        r#"<li><label class="row"><input type="checkbox" name="{}"><span class="text"><b>{}</b></span></label></li>"#,
                        esc(&one.id),
                        esc(&one.name)
                    )
                })
                .collect();
            let rows = format!(
                r#"<li><label class="entry"><span>Who</span><select name="name">{made_here}</select></label></li>{boxes}"#
            );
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
            + &small_form("/users/add", &group("Add someone", &add, PASSWORD_HINT), "Add")
            + &small_form(
                "/users/role",
                &group("Change a role", &change, "It holds at once, and they are signed out."),
                "Change",
            )
            + &group("If every Owner forgets their password", &code, "");
        Answer::page(200, self.page(who, "/users", "Users", &body))
    }

    /// Asks for a change to the accounts. Whoever's it is, is signed out by it.
    fn change_users(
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
    fn copy_user(&self, who: &Account, accounts: &Accounts, asked: &Asked) -> Answer {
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
    fn new_code(&self, then: &str) -> Result<Answer, String> {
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

fn setup_you(name: &str, why: &str) -> Answer {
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
fn code_page(code: &Secret, then: &str, step: Option<(usize, usize)>) -> Answer {
    let words: String = code
        .text()
        .split(' ')
        .map(|word| format!("<li>{}</li>", esc(word)))
        .collect();
    let inside = format!(
        r#"<input type="hidden" name="then" value="{then}"><p class="hint">It is not shown again. Keep it away from the box.</p>"#
    );
    let body = hero(
        &icon("key", "big"),
        "Keep this code",
        "The only way in if every Owner forgets their password. Nobody else has it, including us. Print this page, or write the 24 words down in their order.",
    ) + &format!(r#"<div class="list"><ol class="code">{words}</ol></div>"#)
        + &form("/recovery-code/kept", &inside, "I have written it down")
        + r#"<p class="hint"><a href="/help/one?page=recovery-code">What the code is for</a></p>"#;
    Answer::page(200, alone("Keep this code", step, &body))
}

/// Where a recovery code is typed.
pub(super) fn code_field(more: &str) -> String {
    field(
        "Recovery code",
        "code",
        "text",
        "",
        &format!(r#"autocomplete="off" autocapitalize="none" spellcheck="false" {more}"#),
    )
}

fn recover_page(name: &str, why: &str) -> Answer {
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

fn too_many() -> Answer {
    sorry(429, "Many people are signing in at once. Try again in a moment.")
}

fn secret(asked: &Asked, field: &str) -> Secret {
    Secret::new(asked.typed(field).into())
}

fn role(typed: &str) -> Result<Role, String> {
    match typed {
        "owner" => Ok(Role::Owner),
        "reviewer" => Ok(Role::Reviewer),
        "viewer" => Ok(Role::Viewer),
        _ => Err("choose what they may do".into()),
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::Owner => "Owner",
        Role::Reviewer => "Reviewer",
        Role::Viewer => "Viewer",
    }
}

/// A moment, as a page says it.
pub(super) fn moment(seconds: u64) -> String {
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    format!("{} {hour:02}:{minute:02} UTC", release::list::Day::from_clock(seconds))
}
