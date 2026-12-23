//! A box's own name at pipe (#440). An Owner makes one cluster key at
//! pipe.online and types it in once. Each box of the cluster shows it to
//! pipe with the box's name, and is given a name of its own there
//! (owner-box) and a key that signs in as that name alone. That key is the
//! box's pipe key. The cluster key is passed on and kept nowhere.
//!
//! Before this the boxes of a cluster shared one pipe key, so they were one
//! name on the board, and nobody, the boxes included, could tell which of
//! them had written.

use std::io::Write as _;
use std::process::{Command, Stdio};
use std::sync::OnceLock;

use door::Secret;

static AT: OnceLock<String> = OnceLock::new();

/// Where pipe is asked. Another address is given only by the checks, which
/// have a stand-in for it.
pub fn asked_at(address: String) {
    let _ = AT.set(address);
}

fn at() -> &'static str {
    AT.get().map_or("https://pipe.online", String::as_str)
}

/// The name a box gives pipe: its own, in the letters pipe takes, and with
/// the start of its number when another box of the cluster is called the
/// same (two boxes straight from the factory are).
pub fn machine(name: &str, id: &str, others: &[String]) -> String {
    let plain = |name: &str| {
        let mut out = String::new();
        for c in name.to_lowercase().chars() {
            let c = if c.is_ascii_lowercase() || c.is_ascii_digit() {
                c
            } else {
                '-'
            };
            if c != '-' || !(out.is_empty() || out.ends_with('-')) {
                out.push(c);
            }
        }
        out.trim_end_matches('-').to_string()
    };
    let mut mine = plain(name);
    let short: String = id.chars().take(4).collect();
    if mine.is_empty() {
        mine = "box".into();
    }
    if mine == "box" || others.iter().any(|other| plain(other) == mine) {
        mine.truncate(15);
        mine = format!("{mine}-{short}");
    }
    mine.truncate(20);
    mine
}

/// Shows pipe the cluster key for the box called `machine`: the key that
/// signs in as that box, and the name it has there.
pub fn enroll(cluster_key: &Secret, machine: &str) -> Result<(Secret, String), String> {
    let body = serde_json::json!({
        "key": cluster_key.text().trim(),
        "machine": machine,
        "device": format!("pipeOS box {machine}"),
    });
    let url = format!("{}/auth/alts/cluster/enroll", at());
    // the key goes in by a pipe: a command line can be read by every user
    let mut curl = Command::new("curl")
        .args(["--silent", "--show-error", "--max-time", "6", "--max-filesize", "65536"])
        .args(["--header", "content-type: application/json", "--data-binary", "@-"])
        .args(["--write-out", "\n%{http_code}", &url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if let Some(mut to) = curl.stdin.take() {
        to.write_all(body.to_string().as_bytes()).map_err(|e| e.to_string())?;
    }
    let said = curl.wait_with_output().map_err(|e| e.to_string())?;
    if !said.status.success() {
        let why = String::from_utf8_lossy(&said.stderr);
        return Err(format!(
            "pipe could not be reached, so nothing was changed: {}",
            why.trim()
        ));
    }
    let text = String::from_utf8_lossy(&said.stdout);
    let (answer, status) = text.rsplit_once('\n').unwrap_or(("", &text));
    let answer: serde_json::Value = serde_json::from_str(answer).unwrap_or_default();
    if status != "200" {
        return Err(match answer["error"].as_str() {
            Some(why) => format!("pipe says: {why}"),
            None => format!("pipe did not take the cluster key (its answer was {status})"),
        });
    }
    match (answer["token"].as_str(), answer["nick"].as_str()) {
        (Some(token), Some(nick)) => Ok((Secret::new(token.into()), nick.into())),
        _ => Err("what pipe answered is not a key".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::machine;

    #[test]
    fn a_box_is_called_at_pipe_what_it_is_called_here_and_no_two_boxes_the_same() {
        assert_eq!(machine("Front Desk", "a1b2c3", &["back".into()]), "front-desk");
        // two boxes that still have the name they came with
        assert_eq!(
            machine("10RRSOB400", "a1b2c3", &["10rrsob400".into()]),
            "10rrsob400-a1b2"
        );
        assert_eq!(machine("", "a1b2c3", &[]), "box-a1b2");
        assert!(machine("the-box-in-the-room-at-the-back", "a1b2c3", &[]).len() <= 20);
    }
}
