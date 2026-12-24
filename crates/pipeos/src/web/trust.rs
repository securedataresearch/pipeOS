//! The page that ends the browser's warning on a device (#428).
//!
//! A box signs its own certificates, so a browser that meets it for the
//! first time warns. The authority that signed them can sign for the box's
//! one name and for nothing else (`crypto::certificate`), and it is sent to
//! every browser anyway: handing it over as a file, with how a device is
//! told to trust it, gives nothing away and is open to anyone.

use door::{Request, Response};

use super::html::{alone, esc, group, icon};
use super::http::{Answer, Asked};
use super::pages::{hero, not_now};
use super::{SHARED, Web};
use crate::asks::NOT_AN_ANSWER;

pub const PAGE: &str = "/trust";
pub const FILE: &str = "/trust/pipeos-authority.crt";

/// The line that leads here, on the pages someone sees first.
pub const LINK: &str = r#"<p class="hint"><a href="/trust">Stop the browser's warning on this device</a></p>"#;

/// How each kind of device is told, and what tells them apart in what a
/// browser says of itself. The first that fits is the device's own; the last
/// fits all.
const DEVICES: &[(&[&str], &str, &[&str])] = &[
    (
        &["iPhone", "iPad"],
        "iPhone or iPad",
        &[
            "Press Get the file here, in Safari, and choose Allow.",
            "Open Settings. Press Profile Downloaded, then Install.",
            "In Settings, open General, then About, then Certificate Trust Settings, and switch it on for the pipeOS authority.",
        ],
    ),
    (
        &["Android"],
        "Android phone or tablet",
        &[
            "Press Get the file.",
            "Open Settings and search for CA certificate. Press Install anyway, and choose the file.",
        ],
    ),
    (
        &["Firefox"],
        "Firefox on a computer",
        &[
            "Press Get the file. Firefox asks whether to trust it.",
            "Tick Trust this CA to identify websites, and press OK.",
            "If Firefox saved the file and did not ask: open Settings, search for certificates, press View Certificates, then Authorities, then Import, and choose the file.",
        ],
    ),
    (
        &["Windows"],
        "Chrome or Edge on Windows",
        &[
            "Press Get the file, and open it.",
            "Press Install Certificate. Choose Current User, then Place all certificates in the following store, and pick Trusted Root Certification Authorities.",
            "Press Finish, say Yes, and close the browser and open it again.",
        ],
    ),
    (
        &["Macintosh"],
        "Safari or Chrome on a Mac",
        &[
            "Press Get the file, and open it. Keychain Access adds it.",
            "In Keychain Access, open the pipeOS authority, open Trust, and choose Always Trust.",
        ],
    ),
    (
        &[""],
        "Chrome on Linux",
        &[
            "Press Get the file.",
            "Open Settings, search for certificates, press Manage certificates, and import the file as one you trust.",
        ],
    ),
];

impl Web {
    /// The page or its file, if that is what was asked for. `host` is the
    /// name or address the browser opened, which is one of this box's.
    pub(super) fn trust(&self, asked: &Asked, host: &str) -> Option<Answer> {
        if asked.method != "GET" || ![PAGE, FILE].contains(&asked.path.as_str()) {
            return None;
        }
        let (name, authority) = match self.authority_for(host) {
            Ok(found) => found,
            Err(why) => return Some(not_now(&why)),
        };
        if asked.path == FILE {
            return Some(Answer::file("application/x-x509-ca-cert", authority.into_bytes()));
        }
        let browser = asked.header("user-agent").unwrap_or_default();
        Some(page(&name, host, browser, self.boxes.in_a_cluster()))
    }

    /// The authority that signed for `host`, or for the shared name when the
    /// box was opened by its address: no authority signs for an address.
    fn authority_for(&self, host: &str) -> Result<(String, String), String> {
        let Response::Certificates { certificates } = self.ask(&Request::Certificates {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let named = |name: &str| certificates.iter().find(|one| one.name == name);
        let one = named(host).or_else(|| named(SHARED)).ok_or("there is no certificate")?;
        let authority = second(&one.certificate).ok_or("the certificate has no authority with it")?;
        Ok((one.name.clone(), authority.into()))
    }
}

/// The authority, which comes after the certificate it signed.
fn second(chain: &str) -> Option<&str> {
    const BEGINS: &str = "-----BEGIN CERTIFICATE-----";
    let at = chain.get(1..)?.find(BEGINS)? + 1;
    chain.get(at..)
}

fn page(name: &str, host: &str, browser: &str, in_a_cluster: bool) -> Answer {
    let own = DEVICES
        .iter()
        .position(|(marks, _, _)| marks.iter().any(|mark| browser.contains(mark)))
        .unwrap_or(DEVICES.len() - 1);
    let steps = |at: usize| {
        let (_, title, steps) = DEVICES[at];
        let rows: String = steps
            .iter()
            .enumerate()
            .map(|(i, step)| {
                format!(
                    r#"<li><div class="row"><span class="text">{}. {}</span></div></li>"#,
                    i + 1,
                    esc(step)
                )
            })
            .collect();
        group(title, &rows, "")
    };
    let others: String = (0..DEVICES.len()).filter(|at| *at != own).map(steps).collect();
    let by_number = if host == name {
        String::new()
    } else {
        format!(
            r#"<p class="hint">You opened this box by its number. A browser always warns about a number: after this, open <a href="https://{0}/">{0}</a>.</p>"#,
            esc(name)
        )
    };
    let body = hero(
        &icon("box", "big"),
        "Stop the browser's warning",
        &format!(
            "Your browser warned you because it has not met this box before. Do this once on each device, and it does not warn again for {name}."
        ),
    ) + &by_number
        + &steps(own)
        + &format!(r#"<div class="go"><a class="btn main pill" href="{FILE}">Get the file</a></div>"#)
        + &format!(
            r#"<p class="hint">The file lets this device recognise {} and nothing else: it cannot vouch for any other site.{}</p>"#,
            esc(name),
            if in_a_cluster {
                " If a box is taken out of your cluster the boxes make a new file, and the warning comes back until you do this again."
            } else {
                ""
            }
        )
        + r#"<h2>On another kind of device</h2>"#
        + &others
        + r#"<div class="go"><a class="btn flat" href="/">Back</a></div>"#;
    Answer::page(200, alone("Stop the browser's warning", None, &body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_is_the_authority_and_not_the_certificate_it_signed() {
        let chain = "-----BEGIN CERTIFICATE-----\none\n-----END CERTIFICATE-----\n-----BEGIN CERTIFICATE-----\ntwo\n-----END CERTIFICATE-----\n";
        assert_eq!(
            second(chain),
            Some("-----BEGIN CERTIFICATE-----\ntwo\n-----END CERTIFICATE-----\n")
        );
        assert_eq!(second("-----BEGIN CERTIFICATE-----\none\n"), None);
    }
}
