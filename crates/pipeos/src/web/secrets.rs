//! The keys the box holds for jobs (#521, #578): an Owner types one in, and
//! it is never shown again. It can be replaced and forgotten.

use door::{Account, DeviceSay, PipeDevice, Program, Request, Response, Secret};

use super::Web;
use super::help::Warning;
use super::html::{
    Look, aside, button, copy_line, empty_input, esc, group, hidden, hint_line, icon, labelled_button, link_button,
    press, problem, row, tick_under, typed_row, warning_row,
};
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
        let mut body = problem(why, Warning::KeyRefused);
        let ask = |request: &Request, limit| self.door.ask_within(request, limit);
        let act = |to: &str, more: &str, words: &str| press(to, more, "", &button(Look::Main, words));
        for program in Program::ALL {
            let (version, _) = crate::fetched::state(&ask, program)?;
            let (what, called) = (program.folder(), program.called());
            let to = format!("/secrets/{what}");
            let rows = match &version {
                Some(version) => {
                    row(
                        &icon("yes", "ok"),
                        &format!("The {what} is on"),
                        &format!("{called} {version}, fetched from {}", program.by()),
                        &act(&to, "", "Get the newest"),
                    ) + &row(
                        &icon("no", ""),
                        "Turn it off",
                        "",
                        &act(
                            &format!("{to}/off"),
                            &format!(
                                r#" data-sure="Turn the {what} off?" data-lost="Its program is removed from this box. Jobs that use it stop working until it is on again.""#
                            ),
                            "Turn off",
                        ),
                    )
                }
                None => row(
                    &icon("no", ""),
                    &format!("The {what} is off"),
                    "",
                    &act(&to, "", &format!("Turn the {what} on")),
                ),
            };
            let (title, hint) = match program {
                Program::Claude => (
                    "The assistant",
                    "Turning it on fetches Claude Code from Anthropic, about 300 MB. This page waits while it does. It needs one of the two Claude keys below.",
                ),
                Program::Pipe => (
                    "The board",
                    "Where the boxes of a team talk to each other, and you can read along. Turning it on fetches pipe from pipe.online, about 20 MB. It needs the pipe key below.",
                ),
            };
            body += &group(title, &rows, hint);
        }
        // the build tools: off on a box that only keeps an office's files
        if let Ok((on, _, _)) = crate::fetched::tools(&ask) {
            let rows = if on {
                row(
                    &icon("yes", "ok"),
                    "The build tools are on",
                    "A C compiler, make and Rust",
                    "",
                ) + &row(
                    &icon("no", ""),
                    "Turn them off",
                    "",
                    &act(
                        "/secrets/tools/off",
                        r#" data-sure="Turn the build tools off?" data-lost="They are removed from this box. A job that builds a program stops working until they are on again.""#,
                        "Turn off",
                    ),
                )
            } else {
                row(
                    &icon("no", ""),
                    "The build tools are off",
                    "",
                    &act("/secrets/tools", "", "Turn the build tools on"),
                )
            };
            let hint = "For a box whose assistant writes programs: a C compiler, make and Rust. Turning them on \
                        fetches about 400 MB from Alpine Linux and the Rust project, and takes each file only if \
                        it is the one this version of pipeOS names. This page waits while it does, some minutes. \
                        They take about 1 GB of the box's disk.";
            body += &group("Build tools", &rows, hint);
        }
        let together = self.boxes.in_a_cluster();
        let everywhere = if together {
            tick_under("everywhere", "On every box of the cluster")
        } else {
            String::new()
        };
        for (name, called) in door::KEYS {
            let sent = hidden("name", name);
            let is_held = held.iter().any(|one| one == name);
            let (mark, how, keeps) = if is_held {
                (icon("yes", "ok"), "The box has it. It is not shown again.", "Replace")
            } else {
                (icon("key", ""), "The box has none", "Keep")
            };
            let mut rows = row(&mark, &format!("The {called} key"), how, "");
            let typed = format!(r#"required autocomplete="off" aria-label="The {} key""#, esc(called));
            rows += &typed_row(
                "/secrets/keep",
                "",
                &sent,
                &(empty_input("password", "value", &typed) + &everywhere),
                &labelled_button(Look::Main, &format!("{keeps} the {called} key"), keeps),
            );
            if is_held {
                let sure = format!(
                    r#" data-sure="Forget the {} key?" data-lost="Jobs that are handed it will be without{}.""#,
                    esc(called),
                    if together { ", on every box of the cluster" } else { "" }
                );
                let forget = press("/secrets/forget", &sure, &sent, &button(Look::Soft, "Forget"));
                rows += &row(&icon("no", ""), "Forget it", "", &forget);
            }
            if name == "PIPE_RELAY_TOKEN" {
                let whom = if together {
                    "every box of the cluster"
                } else {
                    "this box"
                };
                let typed = empty_input(
                    "password",
                    "value",
                    r#"required autocomplete="off" aria-label="A cluster key from pipe""#,
                ) + &aside(&format!(
                    "Or a cluster key, made at pipe.online under your names: {whom} then gets a name of its own at pipe, and its own pipe key."
                ));
                rows += &typed_row("/secrets/pipe", "", "", &typed, &button(Look::Main, "Sign in"));
            }
            body += &group(called, &rows, "");
        }
        body += &hint_line("A key is handed to the jobs you choose, on each job's page, and to nothing else.");
        body += &self.resident()?;
        body += &self.devices()?;
        body += &self.remote(&everywhere)?;
        Ok(Answer::page(200, self.page(who, "/secrets", "Secrets", &body)))
    }

    /// Managing the box over ssh: off, or on for one public key.
    /// Whether the box's own assistant may manage the box (#440).
    fn resident(&self) -> Result<String, String> {
        let Response::ResidentManages { on } = self.ask(&Request::ResidentManages {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let hint = "With the assistant and the board on, this box has an assistant of its own that answers what is \
                    written to it on the board. Allowed here, it can also do what the buttons of these pages do: \
                    accept a box, update, start a job. It cannot see passwords, the recovery code or the box's own \
                    keys, and it is not the administrator of the system underneath.";
        let rows = if on {
            let off = press("/secrets/resident/off", "", "", &button(Look::Soft, "No longer"));
            row(&icon("yes", "ok"), "The assistant may manage this box", "", &off)
        } else {
            let sure = r#" data-sure="Let the assistant manage this box?" data-lost="Whoever may write to this box on the board can then have it do what an Owner does on these pages.""#;
            let allow = press("/secrets/resident", sure, "", &button(Look::Main, "Allow"));
            row(&icon("no", ""), "The assistant may not manage this box", "", &allow)
        };
        Ok(group("What this box's own assistant may do", &rows, hint))
    }

    /// The devices a private message may come from (#440): those that wait
    /// for an Owner's yes or no, and those that had one.
    fn devices(&self) -> Result<String, String> {
        let Response::Devices {
            waiting,
            allowed,
            refused,
        } = self.ask(&Request::Devices {})?
        else {
            return Err(NOT_AN_ANSWER.into());
        };
        let say = |device: &PipeDevice, say: &str, look, words: &str, sure: &str| {
            let sent = hidden("key", &device.key) + &hidden("say", say);
            press("/secrets/device", sure, &sent, &button(look, words))
        };
        // as `pipe id` prints it, with the two ends for a first look
        let code = |device: &PipeDevice| {
            let (start, end) = (
                device.key.get(..8),
                device.key.get(device.key.len().saturating_sub(8)..),
            );
            format!("Its code begins {} and ends {}", start.unwrap_or(""), end.unwrap_or(""))
        };
        let mut rows = String::new();
        for device in &waiting {
            let name = format!("A device of {} that this box has not seen before", device.name);
            let yes = r#" data-sure="Is this your device?" data-lost="What it writes to this box is done from now on. Say yes only if the code is the one your device shows.""#;
            rows += &row(&icon("key", ""), &name, &code(device), "");
            rows += &copy_line(&device.key);
            rows += &row(
                &icon("yes", ""),
                "The code is the same",
                "Do what it writes, this message too",
                &say(device, "yes", Look::Main, "Yes, it is mine", yes),
            );
            rows += &row(
                &icon("no", ""),
                "It is not the same, or you do not know it",
                "Its messages are thrown away",
                &say(device, "no", Look::Soft, "No", ""),
            );
        }
        for (devices, mark, is) in [(&allowed, "yes", "may write"), (&refused, "no", "is not listened to")] {
            for device in devices {
                let name = format!("A device of {} {is}", device.name);
                let forget = say(device, "forget", Look::Soft, "Take off the list", "");
                rows += &row(&icon(mark, ""), &name, &code(device), &forget);
            }
        }
        if rows.is_empty() {
            return Ok(rows);
        }
        let hint = "A private message to this box at pipe is done only if it comes from a device an Owner said yes to \
                    here, under the name of whoever owns the group. To see a device's own code, type pipe id on it: the \
                    code is the long row of letters and numbers in quotes. The box can answer privately only if it can see \
                    that name at pipe: there, type pipe quiet presence public.";
        Ok(group("Devices that may write to this box privately", &rows, hint))
    }

    pub(super) fn set_device(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let say = match asked.typed("say") {
            "yes" => DeviceSay::Yes,
            "no" => DeviceSay::No,
            "forget" => DeviceSay::Forget,
            _ => return self.secrets(who, "Say yes, no or forget."),
        };
        let key = asked.typed("key").to_string();
        match self.ask(&Request::SetDevice { key, say }) {
            Ok(_) => Ok(Answer::go_to("/secrets")),
            Err(why) => self.secrets(who, &why),
        }
    }

    /// The one row on Home while a device waits, for an Owner.
    pub(super) fn waiting_devices(&self) -> String {
        let Ok(Response::Devices { waiting, .. }) = self.ask(&Request::Devices {}) else {
            return String::new();
        };
        if waiting.is_empty() {
            return String::new();
        }
        warning_row(
            &icon("key", ""),
            "A device that this box has not seen before wrote to it",
            "Nothing is done with its message until you say whether it is yours.",
            &link_button(Look::Soft, "/secrets", "See it"),
            Warning::DeviceWaits,
        )
    }

    fn remote(&self, everywhere: &str) -> Result<String, String> {
        let Response::Remote { key } = self.ask(&Request::Remote {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let name = self.name_or_default();
        let hint = "For whoever looks after this box from another computer, or an assistant there. Whoever has the \
                    other half of the key can do what the buttons of these pages do, and cannot see passwords, \
                    the recovery code or the box's own keys. It is not the administrator of the system underneath.";
        let rows = match key {
            Some(key) => {
                let sure = format!(
                    r#" data-sure="Turn ssh off?" data-lost="Nobody can manage this box from another computer until it is on again.{}""#,
                    if self.boxes.in_a_cluster() {
                        " It is turned off on every box of the cluster."
                    } else {
                        ""
                    }
                );
                let off = press("/secrets/remote/off", &sure, "", &button(Look::Soft, "Turn off"));
                row(
                    &icon("yes", "ok"),
                    "It is on, for one key",
                    &format!("ssh manage@{name}.local"),
                    "",
                ) + &copy_line(&key)
                    + &row(&icon("no", ""), "Turn it off", "", &off)
            }
            None => {
                row(&icon("no", ""), "It is off", "", "")
                    + &typed_row(
                        "/secrets/remote",
                        "",
                        "",
                        &(empty_input(
                            "text",
                            "key",
                            r#"required autocomplete="off" spellcheck="false" placeholder="ssh-ed25519 AAAA…" aria-label="A public key""#,
                        ) + everywhere),
                        &button(Look::Main, "Turn on"),
                    )
            }
        };
        Ok(group("Managing this box from another computer (ssh)", &rows, hint))
    }

    pub(super) fn set_remote(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let off = asked.path == "/secrets/remote/off";
        let key = (!off).then(|| asked.typed("key").to_string());
        if let Err(why) = self.ask(&Request::SetRemote { key: key.clone() }) {
            return self.secrets(who, &why);
        }
        // turned off, it is off on every box; turned on, it is on where the
        // Owner left that ticked
        let others = if !self.boxes.in_a_cluster() {
            Vec::new()
        } else if off {
            self.boxes.share_key(door::REMOTE_SHARED_AS, None)
        } else if asked.form.contains_key("everywhere") {
            self.boxes
                .share_key(door::REMOTE_SHARED_AS, key.map(Secret::new).as_ref())
        } else {
            Vec::new()
        };
        if others.is_empty() {
            return Ok(Answer::go_to("/secrets"));
        }
        let what = if off {
            "It is off here, and not on"
        } else {
            "It is on here, and not on"
        };
        self.secrets(who, &format!("{what}: {}", others.join("; ")))
    }

    pub(super) fn fetch(&self, who: &Account, program: Program, on: bool) -> Result<Answer, String> {
        let ask = |request: &Request, limit| self.door.ask_within(request, limit);
        let done = if on {
            crate::fetched::turn_on(&ask, program, None).map(|_| ())
        } else {
            crate::fetched::turn_off(&ask, program)
        };
        match done {
            Ok(()) => Ok(Answer::go_to("/secrets")),
            Err(why) => self.secrets(who, &why),
        }
    }

    /// A cluster key of pipe's: this box, and every other of its cluster,
    /// asks pipe for a name of its own and keeps the key for that. The
    /// cluster key is kept by none of them.
    pub(super) fn sign_in_to_pipe(&self, who: &Account, asked: &Asked) -> Result<Answer, String> {
        let cluster_key = Secret::new(asked.typed("value").into());
        let done = crate::pipe_key::enroll(&cluster_key, &self.boxes.name_at_pipe()).and_then(|(value, nick)| {
            let name = "PIPE_RELAY_TOKEN".to_string();
            self.keys_held(&Request::SetKey { name, value })?;
            Ok(nick)
        });
        let nick = match done {
            Ok(nick) => nick,
            Err(why) => return self.secrets(who, &why),
        };
        let others = if self.boxes.in_a_cluster() {
            self.boxes.share_key(door::PIPE_CLUSTER_SHARED_AS, Some(&cluster_key))
        } else {
            Vec::new()
        };
        if others.is_empty() {
            return Ok(Answer::go_to("/secrets"));
        }
        let why = format!(
            "This box is {nick} at pipe. These are not signed in: {}",
            others.join("; ")
        );
        self.secrets(who, &why)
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
