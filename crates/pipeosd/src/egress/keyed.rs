//! A job uses a key without holding it (#521).
//!
//! What a job has where the key would be is a word: 32 random bytes made for
//! one run and one key, and good at that run's own port or socket alone. Its
//! tool sends a request there unencrypted, with the word. Here a new request
//! is built from the parts of that one, to the one site that key is for, over
//! TLS checked against the site, and with the key. Nothing of the job's is
//! decrypted, no certificate is made, and the job does not choose the site.
//!
//! Only the requests named here are passed on ([`route`], and for the
//! resident the one connection of pipe's daemon, [`relay`]); all else is
//! refused, in words that say which request it was. The key is read
//! from the vault for each request: a new one is used at once, and one that
//! was forgotten is used no more. An answer is passed on with few of its
//! headers, uncompressed, never a redirect, and is cut off if the key is in
//! it.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::io::{self, BufRead, BufReader, Cursor, Read, Write};
use std::net::TcpStream;
use std::os::unix::fs::{PermissionsExt, chown};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Mutex, OnceLock, PoisonError};
use std::time::Duration;

mod relay;

use super::{
    FromJob, LONGEST_HEAD, MOST_TUNNELS, Open, ParsedHead, Place, Shared, USED_UP, base64_encode, header_value,
    host_is_allowlisted, resolve_checked, write_http_error, write_http_response,
};

const ANTHROPIC: &str = "api.anthropic.com";
const GITHUB_GIT: &str = "github.com";
const GITHUB_API: &str = "api.github.com";
const PIPE: &str = "pipe.online";

const API_KEY: &str = "ANTHROPIC_API_KEY";
const OAUTH_TOKEN: &str = "CLAUDE_CODE_OAUTH_TOKEN";
const GH_TOKEN: &str = "GH_TOKEN";
const PIPE_TOKEN: &str = "PIPE_RELAY_TOKEN";

/// The system's list of who may vouch for a site.
const ROOTS: &str = "/etc/ssl/certs/ca-certificates.crt";

/// How long either side may say nothing while a request is passed on: an
/// assistant's answer may take ten minutes to begin.
const SILENT: Duration = Duration::from_secs(10 * 60);

/// What a key is for, as a job's plan keeps it beside the key's name: a
/// right that was given for one site is none for another. GitHub's is one
/// site with two names, one for git and one for its API.
#[must_use]
pub fn site_of(name: &str) -> Option<&'static str> {
    match name {
        API_KEY | OAUTH_TOKEN => Some(ANTHROPIC),
        GH_TOKEN => Some(GITHUB_GIT),
        PIPE_TOKEN => Some(PIPE),
        _ => None,
    }
}

/// The words of each job's last run, by its folder, so that one a job
/// printed is not shown to anybody.
static SAID: Mutex<BTreeMap<PathBuf, Vec<String>>> = Mutex::new(BTreeMap::new());

/// `text` without the words of the last run of the job in `folder`.
#[must_use]
pub fn without_words(folder: &Path, mut text: String) -> String {
    let said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    for word in said.get(folder).into_iter().flatten() {
        text = text.replace(word.as_str(), "[a word]");
        text = text.replace(&as_git_sends(word), "[a word]");
    }
    text
}

/// A user and password as `Basic` has them, which is how git sends a key.
fn as_git_sends(key: &str) -> String {
    base64_encode(format!("x-access-token:{key}").as_bytes())
}

struct Key {
    name: &'static str,
    word: String,
}

/// The keys one run of a job may use.
pub struct Keys {
    vault: PathBuf,
    keys: Vec<Key>,
    /// Where gh asks: it speaks plain HTTP to a socket and to nothing else.
    pub(super) socket: Option<UnixListener>,
    /// The folder of that socket, which also tells gh of it.
    gh: Option<PathBuf>,
    roots: OnceLock<Option<crypto::tls::Web>>,
    /// pipe's daemon may connect: the resident's job alone.
    relay: bool,
}

impl Keys {
    /// A word for each of `names`, whose keys are in `vault`.
    pub fn new(vault: PathBuf, names: &[&str]) -> Result<Self, String> {
        let mut keys = Vec::new();
        for (name, _) in door::KEYS {
            if names.contains(&name) {
                let word = crypto::password::token().map_err(|e| e.to_string())?;
                keys.push(Key { name, word });
            }
        }
        Ok(Self {
            vault,
            keys,
            socket: None,
            gh: None,
            roots: OnceLock::new(),
            relay: false,
        })
    }

    fn word(&self, name: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|key| key.name == name)
            .map(|key| key.word.as_str())
    }

    /// Makes the socket gh asks at, in `folder`, which is remade: root's, and
    /// the job's `user` may look in it and change nothing. The socket is that
    /// user's alone.
    pub fn open_socket(&mut self, folder: &Path, user: u32) -> io::Result<()> {
        if self.word(GH_TOKEN).is_none() {
            return Ok(());
        }
        crate::results::remove(folder)?;
        crate::jobs::directory(folder, 0, user, 0o750)?;
        let at = folder.join("sock");
        let socket = UnixListener::bind(&at)?;
        socket.set_nonblocking(true)?;
        chown(&at, Some(user), Some(user))?;
        fs::set_permissions(&at, fs::Permissions::from_mode(0o600))?;
        let config = folder.join("config.yml");
        fs::write(&config, format!("version: \"1\"\nhttp_unix_socket: {}\n", at.display()))?;
        chown(&config, Some(0), Some(user))?;
        fs::set_permissions(&config, fs::Permissions::from_mode(0o640))?;
        self.socket = Some(socket);
        self.gh = Some(folder.into());
        Ok(())
    }

    /// Lets this run's job keep pipe's daemon, with all that the box's name
    /// may do there.
    pub fn pass_the_relay(&mut self) {
        self.relay = true;
    }

    /// Remembers the words of the run of the job in `folder`, in place of
    /// those of the run before.
    pub fn remember(&self, folder: &Path) {
        let words = self.keys.iter().map(|key| key.word.clone()).collect();
        SAID.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(folder.into(), words);
    }

    /// `text` without the words of this run.
    fn without_words(&self, mut text: String) -> String {
        for key in &self.keys {
            text = text.replace(&as_git_sends(&key.word), "[a word]");
            text = text.replace(&key.word, "[a word]");
        }
        text
    }

    /// What the job is started with: its words where its tools look for the
    /// keys, and where those tools are to ask. `address` is the run's port.
    #[must_use]
    pub fn env_vars(&self, address: &str) -> Vec<(String, String)> {
        let mut vars = Vec::new();
        let mut set = |name: &str, value: String| vars.push((name.to_string(), value));
        for key in &self.keys {
            set(key.name, key.word.clone());
        }
        if self.word(API_KEY).or_else(|| self.word(OAUTH_TOKEN)).is_some() {
            set("ANTHROPIC_BASE_URL", format!("http://{address}"));
        }
        if self.word(PIPE_TOKEN).is_some() {
            set("PIPE_SERVER", format!("http://{address}"));
            // pipe's name for sending its token unencrypted: it goes no
            // further than this box, and is a word
            set("PIPE_INSECURE_TRANSPORT", "1".into());
        }
        if let Some(word) = self.word(GH_TOKEN) {
            // git goes by HTTP_PROXY for an http address. A repository keeps
            // the address it had, and gh still knows it for GitHub's
            let config = [
                ("url.http://github.com/.insteadOf", "https://github.com/".to_string()),
                (
                    "http.http://github.com/.extraHeader",
                    format!("Authorization: Basic {}", as_git_sends(word)),
                ),
            ];
            set("GIT_CONFIG_COUNT", config.len().to_string());
            for (n, (key, value)) in config.into_iter().enumerate() {
                set(&format!("GIT_CONFIG_KEY_{n}"), key.into());
                set(&format!("GIT_CONFIG_VALUE_{n}"), value);
            }
        }
        if let Some(folder) = &self.gh {
            set("GH_CONFIG_DIR", folder.display().to_string());
        }
        vars
    }

    /// Whose word a request carries. Every one is compared, each in a time
    /// that does not tell how much of it was right.
    fn asked_with(&self, headers: &[(String, String)]) -> Option<&Key> {
        let authorization = header_value(headers, "authorization").unwrap_or("");
        let (scheme, sent) = authorization.split_once(' ').unwrap_or(("", ""));
        let api_key = header_value(headers, "x-api-key").unwrap_or("");
        let mut found = None;
        for key in &self.keys {
            let same = |sent: &str, word: &str| crypto::same_bytes(sent.as_bytes(), word.as_bytes());
            let is = match key.name {
                API_KEY => same(api_key, &key.word),
                GH_TOKEN if scheme.eq_ignore_ascii_case("basic") => same(sent.trim(), &as_git_sends(&key.word)),
                GH_TOKEN if scheme.eq_ignore_ascii_case("token") => same(sent.trim(), &key.word),
                _ => scheme.eq_ignore_ascii_case("bearer") && same(sent.trim(), &key.word),
            };
            if is {
                found = Some(key);
            }
        }
        found
    }
}

/// How a request came.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Via {
    /// The run's port.
    Port,
    /// The socket for gh.
    Socket,
}

/// Where a request goes, and as what.
#[derive(Debug, PartialEq, Eq)]
struct Route {
    site: &'static str,
    /// The path and what is asked after it, as they are sent on.
    target: String,
}

fn number(part: &str) -> bool {
    !part.is_empty() && part.len() <= 20 && part.bytes().all(|b| b.is_ascii_digit())
}

/// An owner's or a repository's name.
fn name_at_github(part: &str) -> bool {
    !matches!(part, "" | "." | "..") && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

/// What a list of pull requests may be asked by: the branch and the state.
fn picks_pulls(query: &str) -> bool {
    query
        .split('&')
        .all(|one| one.starts_with("head=") || one.starts_with("state="))
}

/// What a list of issues may be asked by: the state, the labels, and which
/// page of how many.
fn picks_issues(query: &str) -> bool {
    query.split('&').all(|one| {
        ["state=", "labels=", "per_page=", "page="]
            .iter()
            .any(|by| one.starts_with(by))
    })
}

/// The one list of what is passed on. `path` begins with a slash and `query`
/// is what followed a `?`. None for anything else.
fn route(name: &str, via: Via, github: bool, method: &str, path: &str, query: Option<&str>) -> Option<Route> {
    let parts: Vec<&str> = path.strip_prefix('/')?.split('/').collect();
    let whole = match query {
        Some(query) => format!("{path}?{query}"),
        None => path.to_string(),
    };
    let to = |site| Some(Route { site, target: whole });
    match (name, via, github) {
        (API_KEY | OAUTH_TOKEN, Via::Port, false) => match (method, parts.as_slice(), query) {
            ("POST", ["v1", "messages"] | ["v1", "messages", "count_tokens"], None | Some("beta=true")) => {
                to(ANTHROPIC)
            }
            _ => None,
        },
        (PIPE_TOKEN, Via::Port, false) if query.is_none() => match (method, parts.as_slice()) {
            ("GET", ["cohorts", "api"]) => to(PIPE),
            ("GET", ["cohorts", group, "board.json"]) if number(group) => to(PIPE),
            ("GET", ["cohorts", group, "board", "thread", thread]) if number(group) && number(thread) => to(PIPE),
            ("POST", ["cohorts", group, "board"]) if number(group) => to(PIPE),
            ("POST", ["cohorts", group, "board", thread, "reply"]) if number(group) && number(thread) => to(PIPE),
            _ => None,
        },
        (GH_TOKEN, Via::Port, true) => match (method, parts.as_slice(), query) {
            ("GET", [owner, repo, "info", "refs"], Some("service=git-upload-pack" | "service=git-receive-pack"))
            | ("POST", [owner, repo, "git-upload-pack" | "git-receive-pack"], None)
                if name_at_github(owner) && name_at_github(repo) =>
            {
                to(GITHUB_GIT)
            }
            _ => None,
        },
        // of GitHub's API, what a team's roles do with a pull request: list a
        // branch's, open one, read one, merge one; and the reading of
        // issues, a list or one. Nothing of GraphQL
        (GH_TOKEN, Via::Socket, false) => {
            let ["repos", owner, repo, what @ ("pulls" | "issues"), under @ ..] = parts.as_slice() else {
                return None;
            };
            let named = name_at_github(owner)
                && name_at_github(repo)
                && match (*what, method, under) {
                    ("pulls", "GET", []) => query.is_none_or(picks_pulls),
                    ("pulls", "POST", []) => query.is_none(),
                    ("pulls", "GET", [pull]) | ("pulls", "PUT", [pull, "merge"]) => number(pull) && query.is_none(),
                    ("issues", "GET", []) => query.is_none_or(picks_issues),
                    ("issues", "GET", [issue]) => number(issue) && query.is_none(),
                    _ => false,
                };
            if named { to(GITHUB_API) } else { None }
        }
        _ => None,
    }
}

/// Whether a request is one that is passed on when nothing follows a `?`.
fn route_named(name: &str, via: Via, github: bool, method: &str, path: &str) -> bool {
    route(name, via, github, method, path, None).is_some()
}

/// The parts of what was asked for: whether it is for `github.com` as a
/// proxy is asked, the path, and what follows a `?`. None for what is for
/// somewhere else, or has a character that no address has.
fn parts_of<'a>(head: &'a ParsedHead, via: Via, address: &str) -> Option<(bool, &'a str, Option<&'a str>)> {
    let target = head.target.as_str();
    if !target.bytes().all(|b| b.is_ascii_graphic()) || target.contains('#') {
        return None;
    }
    let host = header_value(&head.headers, "host");
    let is = |host: Option<&str>, want: &str| host.is_none_or(|host| host.eq_ignore_ascii_case(want));
    let ours = format!("http://{address}");
    let (github, target) = match via {
        Via::Socket if is(host, GITHUB_API) => (false, target),
        Via::Port => match target.strip_prefix("http://github.com") {
            Some(rest) if is(host, GITHUB_GIT) => (true, rest),
            Some(_) => return None,
            None => {
                let rest = target.strip_prefix(&ours).unwrap_or(target);
                if !is(host, address) {
                    return None;
                }
                (false, rest)
            }
        },
        Via::Socket => return None,
    };
    let (path, query) = match target.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (target, None),
    };
    path.starts_with('/').then_some((github, path, query))
}

/// The headers of a job's request that are copied. The box writes the rest.
fn copied_to_the_site(name: &str) -> bool {
    name.starts_with("x-stainless-")
        || matches!(
            name,
            "content-type"
                | "content-encoding"
                | "accept"
                | "user-agent"
                | "git-protocol"
                | "anthropic-version"
                | "anthropic-beta"
                | "anthropic-dangerous-direct-browser-access"
                | "x-app"
                | "x-claude-code-session-id"
                | "x-github-api-version"
                | "graphql-features"
        )
}

/// The headers of a site's answer that the job is given.
fn copied_to_the_job(name: &str) -> bool {
    name.starts_with("x-ratelimit-")
        || name.starts_with("anthropic-ratelimit-")
        || matches!(
            name,
            "content-type"
                | "link"
                | "retry-after"
                | "request-id"
                | "x-request-id"
                | "x-github-request-id"
                | "x-oauth-scopes"
                | "x-should-retry"
        )
}

/// How long a request's or an answer's body is.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum Length {
    None,
    Of(u64),
    Chunked,
}

/// What the headers say of the body; none when they say two things, or
/// something that is not understood.
fn length_of(headers: &[(String, String)]) -> Option<Length> {
    let all = |name: &str| {
        headers
            .iter()
            .filter(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
            .collect::<Vec<_>>()
    };
    match (all("content-length").as_slice(), all("transfer-encoding").as_slice()) {
        ([], []) => Some(Length::None),
        ([length], []) if number(length) => length.parse().ok().map(Length::Of),
        ([], [coding]) if coding.eq_ignore_ascii_case("chunked") => Some(Length::Chunked),
        _ => None,
    }
}

fn broken(why: &str) -> io::Error {
    io::Error::other(why.to_string())
}

/// One line, with its end, of at most `most` bytes.
fn line(from: &mut impl BufRead, most: usize) -> io::Result<String> {
    let mut line = Vec::new();
    from.take(most as u64).read_until(b'\n', &mut line)?;
    let line = line.strip_suffix(b"\r\n").ok_or_else(|| broken("not a whole line"))?;
    String::from_utf8(line.to_vec()).map_err(|_| broken("not text"))
}

/// Hands `each` the body, a part at a time, however it is framed. `None`
/// (of a length) is a body that ends when the connection does.
fn body(
    from: &mut impl BufRead,
    length: Option<u64>,
    chunked: bool,
    mut each: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let mut some = |from: &mut dyn BufRead, mut left: Option<u64>| -> io::Result<()> {
        loop {
            if left == Some(0) {
                return Ok(());
            }
            let part = from.fill_buf()?;
            if part.is_empty() {
                return match left {
                    None => Ok(()),
                    Some(_) => Err(broken("it ended before its end")),
                };
            }
            let take = left.map_or(part.len(), |left| {
                part.len().min(usize::try_from(left).unwrap_or(usize::MAX))
            });
            each(&part[..take])?;
            from.consume(take);
            left = left.map(|left| left - take as u64);
        }
    };
    if !chunked {
        return some(from, length);
    }
    loop {
        let size = line(from, 32)?;
        if size.is_empty() || !size.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(broken("not the size of a chunk"));
        }
        let size = u64::from_str_radix(&size, 16).map_err(|_| broken("too large a chunk"))?;
        if size > 0 {
            some(from, Some(size))?;
        }
        // nothing follows the last chunk but the end: no trailers
        if !line(from, 2)?.is_empty() {
            return Err(broken("a chunk without its end"));
        }
        if size == 0 {
            return Ok(());
        }
    }
}

/// Looks for the key in what is passed on, also where it is in two parts.
///
/// The end of what came is always kept until more comes or the answer is
/// over: as much as the key is long, less one, whatever it is. Were only an
/// end kept that looks like the key's beginning, a job that has a site say
/// its guesses back could tell from what it gets how much of a guess was
/// right, and have the key a character at a time (box-4, 2026-12-25).
struct Search {
    needles: [Vec<u8>; 2],
    /// The end of what came.
    held: Vec<u8>,
}

impl Search {
    fn for_key(key: &str) -> Self {
        Self {
            needles: [key.as_bytes().to_vec(), as_git_sends(key).into_bytes()],
            held: Vec::new(),
        }
    }

    fn finds(&self, data: &[u8]) -> bool {
        self.needles
            .iter()
            .any(|needle| data.windows(needle.len()).any(|at| at == needle))
    }

    /// What may be passed on now that `more` has come; none when the key is
    /// in it.
    fn pass(&mut self, more: &[u8]) -> Option<Vec<u8>> {
        let mut data = std::mem::take(&mut self.held);
        data.extend_from_slice(more);
        if self.finds(&data) {
            return None;
        }
        let longest = self.needles.iter().map(Vec::len).max().unwrap_or(1);
        let keep = data.len().min(longest.saturating_sub(1));
        self.held = data.split_off(data.len() - keep);
        Some(data)
    }
}

fn refuse(job: &mut impl Write, status: u16, reason: &str, why: &str) {
    let _ = write_http_error(job, status, reason, why);
}

/// Refuses a request that is not named, in words that say which it was: to
/// the job, and in the run's record, where an Owner sees what to ask for.
///
/// `for_what_follows` when the request is named and what follows its `?` is
/// not: the words then say that, or they would call a named request refused.
fn not_named(
    job: &mut impl Write,
    via: Via,
    site: &str,
    head: &ParsedHead,
    for_what_follows: bool,
    keys: &Keys,
    shared: &Shared,
) {
    /// How much of a request the words hold.
    const MOST: usize = 120;
    /// How much of that is its beginning, when it is longer: the rest is
    /// its end, which is where a request says what it is after.
    const BEGINNING: usize = 30;
    let (path, follows) = match head.target.split_once('?') {
        Some((path, follows)) => (path, Some(follows)),
        None => (head.target.as_str(), None),
    };
    let asked = match follows {
        Some(follows) if for_what_follows => format!("{} {path} asked with ?{follows}", head.method),
        // without what follows a `?`, which may be long
        _ => format!("{} {path}", head.method),
    };
    // a job has a say in these words, and could put its own word there:
    // it is looked for in what is left once every other character is gone,
    // or a word with one of those in its middle would be whole again
    let plain: String = asked.chars().filter(|c| c.is_ascii_graphic() || *c == ' ').collect();
    let asked: Vec<char> = keys.without_words(plain).chars().collect();
    let asked: String = if asked.len() > MOST {
        let end = &asked[asked.len() - (MOST - BEGINNING - 3)..];
        asked[..BEGINNING].iter().chain(&['.'; 3]).chain(end).collect()
    } else {
        asked.into_iter().collect()
    };
    shared.record_blocked(format!("{site} (not passed on: {asked})"));
    let why = format!("pipeOS does not pass this request on with a key: {asked}");
    if via == Via::Socket {
        // as GitHub says no, so that gh shows the words
        let body = serde_json::json!({ "message": why }).to_string();
        let kind = [("Content-Type", "application/json")];
        let _ = write_http_response(job, 403, "Forbidden", &kind, body.as_bytes());
    } else {
        refuse(job, 403, "Forbidden", &why);
    }
}

/// A connection to `site`, over TLS checked against its name.
fn reach(site: &str, keys: &Keys, shared: &Shared, open: &Open<'_>) -> Result<crypto::tls::ToSite, String> {
    let roots = keys.roots.get_or_init(|| {
        let file = shared.test.roots.as_deref().unwrap_or(Path::new(ROOTS));
        fs::read(file).ok().and_then(|pem| crypto::tls::Web::new(&pem).ok())
    });
    let Some(roots) = roots else {
        return Err("the box cannot check who a site is".into());
    };
    let addr = resolve_checked(site, shared.test.port.unwrap_or(443), shared)?;
    let Ok(upstream) = TcpStream::connect_timeout(&addr, Duration::from_secs(10)) else {
        return Err("the site was not reached".into());
    };
    open.add(&upstream);
    let _ = upstream.set_read_timeout(Some(SILENT));
    let _ = upstream.set_write_timeout(Some(SILENT));
    roots
        .open(site, upstream)
        .map_err(|_| "the site did not prove who it is".into())
}

/// Answers one request that asks for a key to be used.
pub(super) fn answer<S: FromJob>(
    job: &mut S,
    head: ParsedHead,
    via: Via,
    address: &str,
    shared: &Shared,
    open: &Open<'_>,
    asking: Place<'_>,
) {
    let Some(keys) = &shared.keys else {
        return refuse(job, 405, "Method Not Allowed", "only CONNECT is answered here");
    };
    // the daemon's connection has its word inside it, not in a header
    if keys.relay
        && via == Via::Port
        && parts_of(&head, via, address)
            .is_some_and(|(github, path, query)| !github && query.is_none() && relay::is_asked(&head, path))
    {
        return relay::pass(job, head, keys, shared, open, asking);
    }
    let Some(key) = keys.asked_with(&head.headers) else {
        return refuse(job, 401, "Unauthorized", "this is not a word of this run of this job");
    };
    drop(asking);
    if shared.used_bytes.load(Ordering::Relaxed) >= shared.max_bytes {
        return refuse(job, 403, "Forbidden", USED_UP);
    }
    let Some(_tunnel) = Place::take(&shared.tunnels, MOST_TUNNELS) else {
        return refuse(job, 503, "Service Unavailable", "too many sites at once");
    };
    let site = site_of(key.name).unwrap_or_default();
    let parts = parts_of(&head, via, address);
    let route = parts.and_then(|(github, path, query)| route(key.name, via, github, &head.method, path, query));
    let for_what_follows = route.is_none()
        && parts.is_some_and(|(github, path, query)| {
            query.is_some() && route_named(key.name, via, github, &head.method, path)
        });
    let length = length_of(&head.headers);
    let upgrade = header_value(&head.headers, "upgrade").is_some();
    let (Some(route), Some(length), false) = (route, length, upgrade) else {
        let site = if via == Via::Socket { GITHUB_API } else { site };
        return not_named(job, via, site, &head, for_what_follows, keys, shared);
    };
    if !host_is_allowlisted(route.site, &shared.policy) {
        shared.record_blocked(route.site);
        return refuse(job, 403, "Forbidden", "site not on allowlist");
    }
    // read now: a key that was replaced is the new one, and one that was
    // forgotten is none
    let Ok(secret) = fs::read_to_string(keys.vault.join(format!("key-{}", key.name))) else {
        return refuse(job, 401, "Unauthorized", "the box holds this key no longer");
    };
    let mut site_side = match reach(route.site, keys, shared, open) {
        Ok(site_side) => site_side,
        Err(why) => return refuse(job, 502, "Bad Gateway", &why),
    };
    job.silent_for(SILENT);

    let authorization = match (key.name, via, route.site) {
        (API_KEY, ..) => format!("x-api-key: {secret}"),
        (GH_TOKEN, _, GITHUB_GIT) => format!("Authorization: Basic {}", as_git_sends(&secret)),
        (GH_TOKEN, ..) => format!("Authorization: token {secret}"),
        _ => format!("Authorization: Bearer {secret}"),
    };
    let mut request = format!(
        "{} {} HTTP/1.1\r\nHost: {}\r\n{authorization}\r\nAccept-Encoding: identity\r\nConnection: close\r\n",
        head.method, route.target, route.site
    );
    for (name, value) in &head.headers {
        let name = name.to_ascii_lowercase();
        if copied_to_the_site(&name) {
            let _ = write!(request, "{name}: {value}\r\n");
        }
    }
    match length {
        Length::None => {}
        Length::Of(length) => {
            let _ = write!(request, "content-length: {length}\r\n");
        }
        Length::Chunked => request += "transfer-encoding: chunked\r\n",
    }
    request += "\r\n";

    let mut sent = request.len() as u64;
    let mut received = 0;
    let mut answered = false;
    let done = (|| -> io::Result<()> {
        if !shared.take_bytes(sent) {
            return Err(broken("the run's limit is reached"));
        }
        site_side.write_all(request.as_bytes())?;
        if header_value(&head.headers, "expect").is_some() {
            job.write_all(b"HTTP/1.1 100 Continue\r\n\r\n")?;
        }
        if length != Length::None {
            let mut from = BufReader::new(Cursor::new(&head.leftover).chain(&mut *job));
            let chunked = length == Length::Chunked;
            let whole = match length {
                Length::Of(length) => Some(length),
                _ => None,
            };
            body(&mut from, whole, chunked, |part| {
                if !shared.take_bytes(part.len() as u64) {
                    return Err(broken("the run's limit is reached"));
                }
                sent += part.len() as u64;
                if chunked {
                    write!(site_side, "{:x}\r\n", part.len())?;
                    site_side.write_all(part)?;
                    site_side.write_all(b"\r\n")
                } else {
                    site_side.write_all(part)
                }
            })?;
            if chunked {
                site_side.write_all(b"0\r\n\r\n")?;
            }
        }
        site_side.flush()?;
        pass_answer(&mut BufReader::new(&mut site_side), job, &secret, |bytes| {
            answered = true;
            received += bytes;
            shared.take_bytes(bytes)
        })
    })();
    if let Err(why) = done {
        if why.to_string() == KEY_IN_ANSWER {
            shared.record_blocked(format!("{} (an answer with the key in it was stopped)", route.site));
        }
        if !answered {
            refuse(job, 502, "Bad Gateway", "the request could not be passed on");
        }
    }
    shared
        .state
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .record_allowed(route.site, sent, received);
}

const KEY_IN_ANSWER: &str = "the key is in the answer";

/// Reads a site's answer and gives the job what of it a job is given. `count`
/// is told of each part, and says whether the run may still have it.
fn pass_answer(
    site: &mut impl BufRead,
    job: &mut impl Write,
    secret: &str,
    mut count: impl FnMut(u64) -> bool,
) -> io::Result<()> {
    let (status, headers) = loop {
        let mut left = LONGEST_HEAD;
        let mut next = || -> io::Result<String> {
            let line = line(site, left)?;
            left = left.saturating_sub(line.len() + 2);
            Ok(line)
        };
        let first = next()?;
        let status: u16 = first
            .strip_prefix("HTTP/1.")
            .and_then(|rest| rest.split(' ').nth(1))
            .and_then(|status| status.parse().ok())
            .ok_or_else(|| broken("not an answer"))?;
        let mut headers = Vec::new();
        loop {
            let line = next()?;
            if line.is_empty() {
                break;
            }
            let (name, value) = line.split_once(':').ok_or_else(|| broken("not a header"))?;
            // a space in a name would have it pass for another header
            if name.contains([' ', '\t']) || line.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f) {
                return Err(broken("control characters in the answer"));
            }
            headers.push((name.to_ascii_lowercase(), value.trim().to_string()));
        }
        if !(100..200).contains(&status) {
            break (status, headers);
        }
    };
    // said twice, or anything but identity, the last word could be another
    let encodings = headers.iter().filter(|(name, _)| name == "content-encoding");
    let encoded = encodings
        .enumerate()
        .any(|(n, (_, how))| n > 0 || !how.eq_ignore_ascii_case("identity"));
    let why = if (300..400).contains(&status) {
        Some("the site answered with a redirect, which the box does not pass on: ask for the new address itself")
    } else if status == 206 || encoded {
        Some("the site answered in parts or compressed, which the box does not pass on")
    } else {
        None
    };
    if let Some(why) = why {
        // not a 5xx: a tool would ask again and again
        return write_http_error(job, 403, "Forbidden", why);
    }
    let mut search = Search::for_key(secret);
    let mut out = format!("HTTP/1.1 {status} \r\nconnection: close\r\n");
    for (name, value) in headers.iter().filter(|(name, _)| copied_to_the_job(name)) {
        if search.finds(value.as_bytes()) {
            return Err(broken(KEY_IN_ANSWER));
        }
        let _ = write!(out, "{name}: {value}\r\n");
    }
    let (length, chunked) = match length_of(&headers) {
        _ if status == 204 => (Some(0), false),
        Some(Length::Of(length)) => (Some(length), false),
        Some(Length::Chunked) => (None, true),
        Some(Length::None) => (None, false),
        None => return Err(broken("an answer of two lengths")),
    };
    // of an unknown length it is sent on in chunks, so that an answer that
    // was cut off is not taken for a whole one
    match length {
        Some(length) => {
            let _ = write!(out, "content-length: {length}\r\n\r\n");
        }
        None => out += "transfer-encoding: chunked\r\n\r\n",
    }
    if !count(out.len() as u64) {
        return Err(broken("the run's limit is reached"));
    }
    job.write_all(out.as_bytes())?;
    let send = |job: &mut dyn Write, part: &[u8]| -> io::Result<()> {
        if part.is_empty() {
            return Ok(());
        }
        if length.is_none() {
            write!(job, "{:x}\r\n", part.len())?;
            job.write_all(part)?;
            job.write_all(b"\r\n")?;
        } else {
            job.write_all(part)?;
        }
        job.flush()
    };
    body(site, length, chunked, |part| {
        if !count(part.len() as u64) {
            return Err(broken("the run's limit is reached"));
        }
        let part = search.pass(part).ok_or_else(|| broken(KEY_IN_ANSWER))?;
        send(job, &part)
    })?;
    send(job, &search.held)?;
    if length.is_none() {
        job.write_all(b"0\r\n\r\n")?;
    }
    job.flush()
}

#[cfg(test)]
mod tests;
