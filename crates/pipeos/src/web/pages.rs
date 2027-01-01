//! The pages themselves. Whether someone may open one was settled before
//! (`routes.rs`).

use door::{Account, Request, Role, Secret};

use super::help::{self, Warning};
use super::html::{Holder, Look, On, alone, buttons, field, hero, is_owner, link_button, page};
use super::http::{Answer, Asked};
use super::setup::setup_you;
use super::signing_in::recover_page;
use super::{Accounts, Web, held};

/// A page that says why there is no other.
pub fn sorry(status: u16, why: &str) -> Answer {
    let body = hero("", "That did not work", why)
        + &help::line(Warning::Refused)
        + &buttons(&link_button(Look::Soft, "/", "Back to the first page"));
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

pub(super) const PASSWORD_HINT: &str = "12 characters or more. Four ordinary words work well.";
pub(super) const NEW_PASSWORD: &str = r#"autocomplete="new-password" minlength="12""#;

impl Web {
    pub(super) fn open_page(&self, asked: &Asked, who: Option<&Account>, accounts: &Accounts) -> Answer {
        let done = match (asked.method.as_str(), asked.path.as_str(), who) {
            // a machine with no disk is not set up: it waits to be accepted
            ("GET", "/setup", _) if self.has_no_disk() => Ok(self.waits_to_be_accepted()),
            (_, "/setup/name" | "/setup/you" | "/setup/back", _) if self.has_no_disk() => Ok(Answer::go_to("/setup")),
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
            ("POST", "/cluster/start-others", Some(who)) => Ok(self.set_start_others(who, asked)),
            ("POST", "/cluster/power", Some(who)) => Ok(self.power(who, asked)),
            ("POST", "/cluster/pass", Some(who)) => Ok(self.set_pass(who, asked)),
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
            ("POST", "/secrets/device", Some(who)) => self.set_device(who, asked),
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

pub(super) fn secret(asked: &Asked, field: &str) -> Secret {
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

/// A moment, as a page says it.
pub(super) fn moment(seconds: u64) -> String {
    let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
    format!("{} {hour:02}:{minute:02} UTC", release::list::Day::from_clock(seconds))
}
