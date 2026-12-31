//! What a box shows whose data volume is not open (#439): that it is
//! locked, and takes the recovery code; or that the machine's security chip
//! is switched off, and how to switch it on. There is nothing else to see
//! on such a box, so there is no other page.

use std::net::IpAddr;

use door::{Account, Request, Response, Secret, VolumeState};

use super::help::{self, Warning};
use super::html::{Look, alone, form, group, hero, icon, is_owner, link_button, problem, row, steps, warning_row};
use super::http::{Answer, Asked};
use super::pages::{code_field, sorry};
use super::{Web, held};
use crate::asks::NOT_AN_ANSWER;

impl Web {
    /// How the volume was found at the start, and whether the recovery code
    /// opens it.
    fn volume(&self) -> Result<(Option<VolumeState>, bool), String> {
        match self.ask(&Request::Volume {})? {
            Response::Volume { state, code } => Ok((state, code)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// The page of a box without its data volume; `None` when it has it.
    pub(super) fn no_volume(&self, asked: &Asked, from: IpAddr) -> Option<Answer> {
        // it does not change until the box restarts
        let state = match self.volume.get() {
            Some(state) => *state,
            None => match self.volume() {
                Ok((state, _)) => *self.volume.get_or_init(|| state),
                Err(_) => return None,
            },
        };
        let without = !matches!(state?, VolumeState::Encrypted | VolumeState::Plain);
        // what the warning on the locked page leads to
        if without && let Some(answer) = help::without_signing_in(asked) {
            return Some(answer);
        }
        match state? {
            VolumeState::Encrypted | VolumeState::Plain => None,
            VolumeState::NoChip => Some(no_chip()),
            VolumeState::Locked if (asked.method.as_str(), asked.path.as_str()) == ("POST", "/volume/open") => {
                if !held(&self.tries).allows(from) {
                    return Some(sorry(429, "That was a lot of tries. Wait a minute and try again."));
                }
                let code = Secret::new(asked.typed("code").into());
                Some(match self.ask(&Request::OpenVolume { code }) {
                    Ok(_) => opened(),
                    Err(why) => locked(&why),
                })
            }
            VolumeState::Locked => Some(locked("")),
        }
    }

    /// The first page's lines about it: what needs somebody, and what is well.
    pub(super) fn volume_rows(&self, who: &Account) -> (String, String) {
        let well = |text: &str| row(&icon("yes", "ok"), "Files on the box's disk", text, "");
        match self.volume() {
            Ok((Some(VolumeState::Encrypted), code)) => {
                let needs = if code || !is_owner(who) {
                    String::new()
                } else {
                    warning_row(
                        &icon("key", ""),
                        "No recovery code opens this box's files",
                        "If this machine breaks, they are lost with it. Make a new code, and keep it on paper",
                        &link_button(Look::Soft, "/users", "See users"),
                        Warning::NoCodeForFiles,
                    )
                };
                (
                    needs,
                    well("Encrypted. Only this machine and the recovery code open them"),
                )
            }
            Ok((Some(VolumeState::Plain), _)) => (
                String::new(),
                warning_row(
                    &icon("key", ""),
                    "Files on the box's disk",
                    "Not encrypted: whoever takes the disk can read them. A box started from a new stick encrypts them",
                    "",
                    Warning::NotEncrypted,
                ),
            ),
            _ => Default::default(),
        }
    }
}

fn locked(why: &str) -> Answer {
    let body = hero(
        &icon("key", "big"),
        "This box is locked",
        "Its disk is from another machine, or this machine's security chip was cleared. Its files are there, and encrypted.",
    ) + &form(
        "/volume/open",
        &(problem(why, Warning::Locked)
            + &group(
                "",
                &code_field("autofocus required"),
                "The 24 words on paper, in their order. After this the box opens by itself on this machine, and no longer on the one it came from.",
            )),
        "Open",
    ) + &help::line(Warning::Locked);
    Answer::page(200, alone("This box is locked", None, &body))
}

fn opened() -> Answer {
    let body = hero(
        &icon("yes", "big"),
        "The box is open",
        "It restarts now, and is back in about a minute.",
    );
    Answer::page(200, alone("The box is open", None, &body)).with("Refresh", "60; url=/".into())
}

fn no_chip() -> Answer {
    let body = hero(
        &icon("key", "big"),
        "Switch on the security chip",
        "This box encrypts its files, and the key is kept by the machine's security chip (TPM 2.0), which is switched off or missing.",
    ) + &steps(&[
        "Plug in a screen and a keyboard, and restart the machine.",
        "Press F1 as it starts, to open its settings.",
        "Under Security, find Security Chip or TPM 2.0, and switch it on.",
        "Save with F10. The box starts, and setup goes on here.",
    ]);
    Answer::page(200, alone("Switch on the security chip", None, &body)).with("Refresh", "30".into())
}
