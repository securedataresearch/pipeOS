//! Turning the assistant on (#578): the box fetches Claude Code from
//! Anthropic, since pipeOS ships nothing of theirs, and `pipeosd` keeps it
//! only if it has the checksum Anthropic publishes for it.
//!
//! The dashboard's button and the command `pipeos assistant on` both go
//! through [`turn_on`]. The fetching is done here, by a user who is not
//! root, with the image's own `curl`. Nothing about the box is sent; the
//! other side sees the address the request came from, as with any.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use door::{Request, Response};

/// Where Anthropic publishes it: `latest` names the version, and
/// `VERSION/manifest.json` gives each build's checksum and size.
pub const SITE: &str = "downloads.claude.ai";
const HERE: &str = "https://downloads.claude.ai/claude-code-releases";

/// The build for this system: Alpine's C library, on this kind of machine.
const BUILD: &str = "linux-x64-musl";

/// The program is some 300 MB. Nothing larger than this is taken.
const LARGEST: &str = "1073741824";

/// As [`crate::asks::Asks::ask_within`].
pub type Ask<'a> = &'a dyn Fn(&Request, Duration) -> Result<Response, String>;

fn curl(url: &str, encrypted_only: bool, largest: &str, seconds: &str) -> Command {
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--silent", "--show-error", "--location"]);
    curl.args(["--max-time", seconds, "--max-filesize", largest]);
    if encrypted_only {
        curl.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    curl.arg(url);
    curl
}

fn text(url: &str, encrypted_only: bool) -> Result<String, String> {
    let said = curl(url, encrypted_only, "1048576", "60")
        .output()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if !said.status.success() {
        let why = String::from_utf8_lossy(&said.stderr);
        return Err(format!("the assistant could not be fetched: {}", why.trim()));
    }
    String::from_utf8(said.stdout).map_err(|_| "what Anthropic's site answered is not text".into())
}

/// The version the box has, if the assistant is on, and where a fetched
/// program is left for `pipeosd`.
pub fn state(ask: Ask) -> Result<(Option<String>, String), String> {
    match ask(&Request::Assistant {}, door::TIMEOUT)? {
        Response::Assistant { version, incoming } => Ok((version, incoming)),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// Fetches the newest program from Anthropic, or from `from`, and has
/// `pipeosd` keep it. Gives its version.
pub fn turn_on(ask: Ask, from: Option<&str>) -> Result<String, String> {
    let (here, encrypted_only) = (from.unwrap_or(HERE), from.is_none());
    let (_, incoming) = state(ask)?;
    let version = text(&format!("{here}/latest"), encrypted_only)?;
    let version = version.trim().to_string();
    if version.is_empty() || version.len() > 32 || !version.bytes().all(|b| b.is_ascii_digit() || b == b'.') {
        return Err("Anthropic's site did not say which version is the newest".into());
    }
    let manifest = text(&format!("{here}/{version}/manifest.json"), encrypted_only)?;
    let manifest: serde_json::Value =
        serde_json::from_str(&manifest).map_err(|_| "Anthropic's list of builds could not be read".to_string())?;
    let build = &manifest["platforms"][BUILD];
    let (Some(checksum), Some(size)) = (build["checksum"].as_str(), build["size"].as_u64()) else {
        return Err("Anthropic's list of builds has none for this system".into());
    };
    let file = Path::new(&incoming).join("claude");
    let _ = fs::remove_file(&file);
    let fetched = curl(
        &format!("{here}/{version}/{BUILD}/claude"),
        encrypted_only,
        LARGEST,
        "1800",
    )
    .arg("--output")
    .arg(&file)
    .output()
    .map_err(|e| format!("curl could not be run: {e}"))?;
    if !fetched.status.success() {
        let _ = fs::remove_file(&file);
        let why = String::from_utf8_lossy(&fetched.stderr);
        return Err(format!("the assistant could not be fetched: {}", why.trim()));
    }
    if fs::metadata(&file).map(|about| about.len()).ok() != Some(size) {
        let _ = fs::remove_file(&file);
        return Err("what was fetched is not as long as Anthropic says the program is".into());
    }
    let keep = Request::KeepAssistant {
        version: version.clone(),
        checksum: checksum.into(),
    };
    match ask(&keep, door::UPDATE_LIMIT)? {
        Response::Assistant { .. } => Ok(version),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// The box has no program of the assistant any more.
pub fn turn_off(ask: Ask) -> Result<(), String> {
    ask(&Request::RemoveAssistant {}, door::TIMEOUT).map(|_| ())
}
