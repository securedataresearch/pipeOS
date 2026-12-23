//! Turning the assistant or the board on (#578): the box fetches Claude
//! Code from Anthropic, or pipe from pipe's own site, since pipeOS ships
//! neither, and `pipeosd` keeps it only if it has the checksum its
//! publisher gives for it.
//!
//! The dashboard's buttons and the commands `pipeos assistant on` and
//! `pipeos board on` all go through [`turn_on`]. The fetching is done here,
//! by a user who is not root, with the image's own `curl`. Nothing about
//! the box is sent; the other side sees the address the request came from,
//! as with any.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::time::Duration;

use door::{Program, Request, Response};

/// Where Anthropic publishes Claude Code: `latest` names the version, and
/// `VERSION/manifest.json` gives each build's checksum and size.
const CLAUDE: &str = "https://downloads.claude.ai/claude-code-releases";

/// Where pipe says which version is the newest and what its digests are,
/// and where the program itself is kept.
const PIPE: &str = "https://pipe.online";
const PIPE_PROGRAM: &str = "https://release.pipeterminal.com";

/// The build of each for this system: Alpine's C library, on this kind of
/// machine.
const CLAUDE_BUILD: &str = "linux-x64-musl";
const PIPE_BUILD: &str = "linux-x86_64-musl";

/// Claude Code is some 300 MB, pipe some 20. Nothing larger than this is
/// taken.
const LARGEST: &str = "1073741824";

/// As [`crate::asks::Asks::ask_within`].
pub type Ask<'a> = &'a dyn Fn(&Request, Duration) -> Result<Response, String>;

/// The sites a box asks for a program, for "What leaves this box".
pub fn sites(program: Program) -> &'static [&'static str] {
    match program {
        Program::Claude => &["downloads.claude.ai"],
        Program::Pipe => &["pipe.online", "release.pipeterminal.com"],
    }
}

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

fn text(program: Program, url: &str, encrypted_only: bool) -> Result<String, String> {
    let said = curl(url, encrypted_only, "1048576", "60")
        .output()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if !said.status.success() {
        let why = String::from_utf8_lossy(&said.stderr);
        return Err(format!("{} could not be fetched: {}", program.called(), why.trim()));
    }
    String::from_utf8(said.stdout).map_err(|_| format!("what {}'s site answered is not text", program.by()))
}

/// The version the box has, if the program is on, and where a fetched one
/// is left for `pipeosd`.
pub fn state(ask: Ask, program: Program) -> Result<(Option<String>, String), String> {
    match ask(&Request::Fetched { program }, door::TIMEOUT)? {
        Response::Fetched { version, incoming } => Ok((version, incoming)),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// What a publisher says of its newest program: the version, its checksum,
/// where it is, and how long it is if that is said.
struct Newest {
    version: String,
    checksum: String,
    at: String,
    size: Option<u64>,
}

fn is_a_version(version: &str) -> bool {
    !version.is_empty() && version.len() <= 32 && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

fn newest(program: Program, from: Option<&str>) -> Result<Newest, String> {
    let (by, encrypted_only) = (program.by(), from.is_none());
    let no_version = || format!("{by}'s site did not say which version is the newest");
    let no_list = || format!("{by}'s list of builds could not be read");
    let no_build = || format!("{by}'s list of builds has none for this system");
    match program {
        Program::Claude => {
            let here = from.unwrap_or(CLAUDE);
            let version = text(program, &format!("{here}/latest"), encrypted_only)?;
            let version = version.trim().to_string();
            if !is_a_version(&version) {
                return Err(no_version());
            }
            let manifest = text(program, &format!("{here}/{version}/manifest.json"), encrypted_only)?;
            let manifest: serde_json::Value = serde_json::from_str(&manifest).map_err(|_| no_list())?;
            let build = &manifest["platforms"][CLAUDE_BUILD];
            let (Some(checksum), Some(size)) = (build["checksum"].as_str(), build["size"].as_u64()) else {
                return Err(no_build());
            };
            Ok(Newest {
                at: format!("{here}/{version}/{CLAUDE_BUILD}/claude"),
                version,
                checksum: checksum.into(),
                size: Some(size),
            })
        }
        Program::Pipe => {
            let said = text(program, &format!("{}/version", from.unwrap_or(PIPE)), encrypted_only)?;
            let said: serde_json::Value = serde_json::from_str(&said).map_err(|_| no_list())?;
            let version = said["latest"].as_str().unwrap_or_default().to_string();
            if !is_a_version(&version) {
                return Err(no_version());
            }
            let checksum = said["blake3"][PIPE_BUILD].as_str().ok_or_else(no_build)?;
            Ok(Newest {
                at: format!("{}/pipe-{PIPE_BUILD}", from.unwrap_or(PIPE_PROGRAM)),
                version,
                checksum: checksum.into(),
                size: None,
            })
        }
    }
}

/// Fetches the newest program from its publisher, or from `from`, and has
/// `pipeosd` keep it. Gives its version.
pub fn turn_on(ask: Ask, program: Program, from: Option<&str>) -> Result<String, String> {
    let (_, incoming) = state(ask, program)?;
    let newest = newest(program, from)?;
    let file = Path::new(&incoming).join(program.file());
    let _ = fs::remove_file(&file);
    let fetched = curl(&newest.at, from.is_none(), LARGEST, "1800")
        .arg("--output")
        .arg(&file)
        .output()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if !fetched.status.success() {
        let _ = fs::remove_file(&file);
        let why = String::from_utf8_lossy(&fetched.stderr);
        return Err(format!("{} could not be fetched: {}", program.called(), why.trim()));
    }
    let long = fs::metadata(&file).map(|about| about.len()).ok();
    if newest.size.is_some() && long != newest.size {
        let _ = fs::remove_file(&file);
        return Err(format!(
            "what was fetched is not as long as {} says the program is",
            program.by()
        ));
    }
    let keep = Request::KeepFetched {
        program,
        version: newest.version.clone(),
        checksum: newest.checksum,
    };
    match ask(&keep, door::UPDATE_LIMIT)? {
        Response::Fetched { .. } => Ok(newest.version),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// Whether the box has its build tools (#440), where fetched files are
/// left for `pipeosd`, and where this version's list has each fetched from.
pub fn tools(ask: Ask) -> Result<(bool, String, Vec<String>), String> {
    match ask(&Request::BuildTools {}, door::TIMEOUT)? {
        Response::BuildTools { on, incoming, from } => Ok((on, incoming, from)),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// The sites the build tools are fetched from, as the list has them.
pub fn tools_sites(from: &[String]) -> Vec<&str> {
    let mut sites: Vec<&str> = from
        .iter()
        .filter_map(|address| address.split_once("://")?.1.split('/').next())
        .collect();
    sites.sort_unstable();
    sites.dedup();
    sites
}

/// Fetches every file of the list, each from where the list says or from
/// the folder `from`, and has `pipeosd` take them in: it does so only if
/// each is the file the list names. Gives how many there were.
pub fn tools_on(ask: Ask, from: Option<&str>) -> Result<usize, String> {
    let (_, incoming, listed) = tools(ask)?;
    for address in &listed {
        let name = address.rsplit('/').next().unwrap_or_default();
        let file = Path::new(&incoming).join(name);
        let _ = fs::remove_file(&file);
        let at = from.map_or_else(|| address.clone(), |from| format!("{from}/{name}"));
        let fetched = curl(&at, from.is_none(), LARGEST, "1800")
            .arg("--output")
            .arg(&file)
            .output()
            .map_err(|e| format!("curl could not be run: {e}"))?;
        if !fetched.status.success() {
            let _ = fs::remove_file(&file);
            let why = String::from_utf8_lossy(&fetched.stderr);
            let why = if why.contains("(23)") {
                "there is no room left on the data volume"
            } else {
                why.trim()
            };
            return Err(format!("{name} of the build tools could not be fetched: {why}"));
        }
    }
    match ask(&Request::KeepBuildTools {}, door::UPDATE_LIMIT)? {
        Response::BuildTools { on: true, .. } => Ok(listed.len()),
        _ => Err(crate::asks::NOT_AN_ANSWER.into()),
    }
}

/// The box has no build tools any more.
pub fn tools_off(ask: Ask) -> Result<(), String> {
    ask(&Request::RemoveBuildTools {}, door::TIMEOUT).map(|_| ())
}

/// The box has no program of it any more.
pub fn turn_off(ask: Ask, program: Program) -> Result<(), String> {
    ask(&Request::RemoveFetched { program }, door::TIMEOUT).map(|_| ())
}
