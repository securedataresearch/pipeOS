//! What a job may reach on the network (#571).
//!
//! A job's user reaches nothing: the firewall drops whatever it sends
//! (`firewall.nft`, `chain output`), except to the ports on this box where
//! this program listens. A run of a job that an Owner allowed sites for gets
//! one of those ports and a word of its own for that run, in `HTTPS_PROXY`.
//! What is asked for there is a tunnel to a site (`CONNECT host:443`), and
//! it is opened when the site is one of the job's, its name leads to a
//! public address, and it answers with TLS 1.3. What goes through is counted
//! and limited, and written down for whoever reviews the run.
//!
//! The same port also takes a request that is to be sent on with one of the
//! box's keys ([`keyed`]).
//!
//! What this cannot stop: a site that keeps what it is sent is a way out for
//! whatever the job could read, up to the limit. Allowing a site is trusting
//! it with the job's files.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read, Write};
use std::net::{IpAddr, Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use door::{DEFAULT_EGRESS_MAX_BYTES, EgressPolicy, EgressSummary, HostTraffic, OTHER_SITES};

// nothing hands a job a word yet: the pull request that does takes this away
#[allow(dead_code)]
pub mod keyed;

/// First loopback port reserved for per-run egress proxies (matched by `firewall.nft`).
pub const FIRST_PORT: u16 = 38_000;
/// Last loopback port reserved for per-run egress proxies.
pub const LAST_PORT: u16 = 38_099;

/// Maximum concurrent proxy connections per job run.
const MOST_TUNNELS: usize = 8;

/// How many may be asking at once, which takes no word: any job can connect
/// here, and must not fill the places of the run this is for.
const MOST_ASKING: usize = 32;

/// How many refusals of one run are kept, and how long each may be.
const MOST_REFUSALS: usize = 20;

/// How many sites of one run are kept each by name; the rest are counted
/// together under [`door::OTHER_SITES`].
const MOST_SITES: usize = 20;
const LONGEST_REFUSAL: usize = 100;

/// What a job is told that has moved all a run may.
const USED_UP: &str = "this run has sent and fetched as much as it may";

/// How long whoever connects has to say all of what it asks.
const TO_ASK: Duration = Duration::from_secs(2);

/// Maximum HTTP request head size accepted from a job.
const LONGEST_HEAD: usize = 32 * 1024;

/// The ports, which this program holds from its start to its end. A job
/// may listen on this box too, and a port left free between runs would be
/// one a job could take: to stand in for the proxy of another, or to be
/// spoken to by another, which the firewall lets through to these ports.
static HELD: Mutex<Vec<TcpListener>> = Mutex::new(Vec::new());

/// How many that wait at a port are let go in one turn.
const MOST_WAITING: usize = 256;

/// Lets go whoever connected to a port that no run has: it was meant for
/// no run, and would wait there, with what it sent, for the next.
fn empty(listener: &TcpListener) {
    for _ in 0..MOST_WAITING {
        if listener.accept().is_err() {
            break;
        }
    }
}

/// Takes every port there is for jobs, and says how many could not be had.
/// They never wait for a connection: a port is asked whether there is one.
pub fn hold_ports() -> usize {
    let mut held = HELD.lock().unwrap_or_else(PoisonError::into_inner);
    held.extend(
        (FIRST_PORT..=LAST_PORT)
            .filter_map(|port| TcpListener::bind((Ipv4Addr::LOCALHOST, port)).ok())
            .filter(|listener| listener.set_nonblocking(true).is_ok()),
    );
    let missing = usize::from(LAST_PORT - FIRST_PORT) + 1 - held.len();
    drop(held);
    let emptied = thread::Builder::new().name("egress-ports".into()).spawn(|| {
        loop {
            thread::sleep(Duration::from_secs(1));
            HELD.lock()
                .unwrap_or_else(PoisonError::into_inner)
                .iter()
                .for_each(empty);
        }
    });
    if let Err(why) = emptied {
        eprintln!("pipeosd: the ports for jobs' sites are not emptied between runs: {why}");
    }
    missing
}

/// A port for one run, which goes back when its [`RunningProxy`] ends.
pub fn a_port() -> Result<TcpListener, String> {
    let listener = HELD
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .pop()
        .ok_or("no port is free for the job to reach its sites through")?;
    empty(&listener);
    Ok(listener)
}

fn give_back(listener: TcpListener) {
    let ours = listener
        .local_addr()
        .is_ok_and(|addr| (FIRST_PORT..=LAST_PORT).contains(&addr.port()));
    if ours {
        HELD.lock().unwrap_or_else(PoisonError::into_inner).push(listener);
    }
}

/// Test-only options for running `pipeosd` without root/`nftables` or DNS.
#[derive(Debug, Clone, Default)]
pub struct TestOptions {
    /// Allow `127.0.0.1` upstream destinations and non-443 ports.
    pub allow_loopback: bool,
    /// Static hostname -> IP overrides for offline integration tests.
    pub host_overrides: BTreeMap<String, IpAddr>,
    /// Who vouches for a stand-in of a site that a key is for, and the port
    /// it is at, in place of the system's list and 443.
    pub roots: Option<std::path::PathBuf>,
    pub port: Option<u16>,
}

/// A live ephemeral egress proxy bound for one job run.
pub struct RunningProxy {
    addr: SocketAddr,
    token: String,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<AuditState>>,
    shared: Option<Arc<Shared>>,
    accept_thread: Option<JoinHandle<()>>,
    listener: Option<Arc<TcpListener>>,
}

#[derive(Default)]
struct AuditState {
    allowed: BTreeMap<String, HostTraffic>,
    blocked: BTreeSet<String>,
}

impl AuditState {
    /// The words are partly the job's own, so they are cut to the length
    /// of a name, and few are kept: this is read by people.
    fn record_blocked(&mut self, item: String) {
        if self.blocked.len() < MOST_REFUSALS {
            self.blocked.insert(item.chars().take(LONGEST_REFUSAL).collect());
        }
    }

    fn record_allowed(&mut self, host: &str, sent: u64, received: u64) {
        // with a site allowed as *.example.com there is no end of names
        let host = if self.allowed.contains_key(host) || self.allowed.len() < MOST_SITES {
            host
        } else {
            OTHER_SITES
        };
        let entry = self.allowed.entry(host.into()).or_insert(HostTraffic {
            host: host.into(),
            requests: 0,
            bytes_sent: 0,
            bytes_received: 0,
        });
        entry.requests = entry.requests.saturating_add(1);
        entry.bytes_sent = entry.bytes_sent.saturating_add(sent);
        entry.bytes_received = entry.bytes_received.saturating_add(received);
    }

    fn into_summary(self) -> EgressSummary {
        EgressSummary {
            allowed: self.allowed.into_values().collect(),
            blocked: self.blocked.into_iter().collect(),
        }
    }
}

struct Shared {
    policy: EgressPolicy,
    expected_proxy_auth: String,
    deadline: Instant,
    max_bytes: u64,
    used_bytes: AtomicU64,
    test: TestOptions,
    state: Arc<Mutex<AuditState>>,
    /// Every connection that is open, by who asked.
    open: Mutex<BTreeMap<u64, Vec<Box<dyn Shut>>>>,
    /// The keys this run may use, and the words it asks for them with.
    keys: Option<keyed::Keys>,
    opened: AtomicU64,
    /// The run is over.
    over: AtomicBool,
    asking: AtomicUsize,
    tunnels: AtomicUsize,
}

/// One of a counted number of places, given up when dropped.
struct Place<'a>(&'a AtomicUsize);

impl<'a> Place<'a> {
    fn take(taken: &'a AtomicUsize, most: usize) -> Option<Self> {
        if taken.fetch_add(1, Ordering::SeqCst) < most {
            return Some(Self(taken));
        }
        taken.fetch_sub(1, Ordering::SeqCst);
        None
    }
}

impl Drop for Place<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// A connection that the end of the run shuts.
trait Shut: Send + Sync {
    fn shut(&self);
    fn another(&self) -> Option<Box<dyn Shut>>;
}

/// One that a job made: to the run's port, or to its socket for gh.
trait FromJob: Read + Write + Shut {
    /// Each read gives up after `read`; each write after ten seconds, until
    /// [`FromJob::silent_for`] says otherwise.
    fn read_for(&self, read: Duration);
    fn silent_for(&self, silence: Duration);
    /// Ends it after an answer. What the job was still sending is read and
    /// left, or closing would take the answer back.
    fn end(&mut self) {
        self.no_more_answer();
        self.read_for(Duration::from_secs(1));
        let _ = io::copy(&mut self.take(1024 * 1024), &mut io::sink());
        self.shut();
    }
    fn no_more_answer(&self);
}

macro_rules! from_job {
    ($stream:ty) => {
        impl Shut for $stream {
            fn shut(&self) {
                let _ = self.shutdown(Shutdown::Both);
            }
            fn another(&self) -> Option<Box<dyn Shut>> {
                self.try_clone().ok().map(|stream| Box::new(stream) as _)
            }
        }
        impl FromJob for $stream {
            fn no_more_answer(&self) {
                let _ = self.shutdown(Shutdown::Write);
            }
            fn read_for(&self, read: Duration) {
                let _ = self.set_write_timeout(Some(Duration::from_secs(10)));
                let _ = self.set_read_timeout(Some(read));
            }
            fn silent_for(&self, silence: Duration) {
                let _ = self.set_write_timeout(Some(silence));
                let _ = self.set_read_timeout(Some(silence));
            }
        }
    };
}
from_job!(TcpStream);
from_job!(UnixStream);

impl Shared {
    fn take_bytes(&self, amount: u64) -> bool {
        atomic_take(&self.used_bytes, self.max_bytes, amount)
    }

    fn record_blocked(&self, what: impl Into<String>) {
        self.state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record_blocked(what.into());
    }
}

impl RunningProxy {
    /// Answers on `listener` (see [`a_port`]) for one run of a job.
    pub fn start(
        listener: TcpListener,
        policy: EgressPolicy,
        deadline: Instant,
        test: TestOptions,
        mut keys: Option<keyed::Keys>,
    ) -> Result<Self, String> {
        // from here the port goes back whatever fails: `held` is dropped
        let mut held = Self::holding(listener);
        let listener = Arc::clone(held.listener.as_ref().ok_or("no port")?);
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("the port for the job's sites cannot be used: {e}"))?;
        let addr = listener
            .local_addr()
            .map_err(|e| format!("the port for the job's sites cannot be read: {e}"))?;
        let token = crypto::password::token().map_err(|e| e.to_string())?;
        let expected_proxy_auth = base64_encode(format!("job:{token}").as_bytes());
        let max_bytes = policy.max_bytes.unwrap_or(DEFAULT_EGRESS_MAX_BYTES);
        let state = Arc::new(Mutex::new(AuditState::default()));
        let socket = keys.as_mut().and_then(|keys| keys.socket.take());
        let shared = Arc::new(Shared {
            policy,
            expected_proxy_auth,
            deadline,
            max_bytes,
            used_bytes: AtomicU64::new(0),
            test,
            state: Arc::clone(&state),
            open: Mutex::default(),
            keys,
            opened: AtomicU64::new(0),
            over: AtomicBool::new(false),
            asking: AtomicUsize::new(0),
            tunnels: AtomicUsize::new(0),
        });
        let stop = Arc::new(AtomicBool::new(false));
        let stop_loop = Arc::clone(&stop);
        let in_loop = Arc::clone(&shared);
        let accept_thread = thread::Builder::new()
            .name(format!("egress-{}", addr.port()))
            .spawn(move || accept_loop(&listener, socket.as_ref(), &stop_loop, &in_loop))
            .map_err(|e| format!("the job's way to its sites could not start: {e}"))?;
        held.addr = addr;
        held.token = token;
        held.stop = stop;
        held.state = state;
        held.shared = Some(shared);
        held.accept_thread = Some(accept_thread);
        Ok(held)
    }

    /// With the port and nothing else yet.
    fn holding(listener: TcpListener) -> Self {
        Self {
            addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
            token: String::new(),
            stop: Arc::default(),
            state: Arc::default(),
            shared: None,
            accept_thread: None,
            listener: Some(Arc::new(listener)),
        }
    }

    /// Environment variables passed to the job process.
    #[must_use]
    pub fn env_vars(&self) -> Vec<(String, String)> {
        let proxy = format!("http://job:{}@{}", self.token, self.addr);
        let proxies = [
            ("HTTP_PROXY", proxy.clone()),
            ("HTTPS_PROXY", proxy.clone()),
            ("http_proxy", proxy.clone()),
            ("https_proxy", proxy),
            ("NO_PROXY", "127.0.0.1".into()),
            ("no_proxy", "127.0.0.1".into()),
        ];
        let mut vars: Vec<(String, String)> = proxies.map(|(name, value)| (name.to_string(), value)).into();
        if let Some(keys) = self.shared.as_ref().and_then(|shared| shared.keys.as_ref()) {
            vars.extend(keys.env_vars(&self.addr.to_string()));
        }
        vars
    }

    /// Ends it, and says what went through it and what was refused.
    pub fn finish(mut self) -> EgressSummary {
        self.stop();
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *guard).into_summary()
    }

    fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(shared) = &self.shared {
            // the run is over: nothing that is still open is waited for
            shared.over.store(true, Ordering::SeqCst);
            for streams in shared.open.lock().unwrap_or_else(PoisonError::into_inner).values() {
                streams.iter().for_each(|stream| stream.shut());
            }
        }
        if let Some(accepting) = self.accept_thread.take() {
            let _ = accepting.join();
        }
        // nobody else has it once the thread is over, or was never started
        if let Some(listener) = self.listener.take().and_then(Arc::into_inner) {
            give_back(listener);
        }
    }
}

/// However a run ends, also one that never began: its port goes back.
impl Drop for RunningProxy {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Answers whoever connects, until the run is over. The port is asked, not
/// waited at, so that the end of the run needs nothing to arrive.
fn accept_loop(listener: &TcpListener, socket: Option<&UnixListener>, stop: &AtomicBool, shared: &Arc<Shared>) {
    let mut workers = Vec::<JoinHandle<()>>::new();
    let address = listener.local_addr().map(|addr| addr.to_string()).unwrap_or_default();
    while !stop.load(Ordering::SeqCst) {
        let at_port = listener.accept().ok().map(|(stream, _)| stream);
        let at_socket = socket.and_then(|socket| socket.accept().ok()).map(|(stream, _)| stream);
        if at_port.is_none() && at_socket.is_none() {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        if let Some(stream) = at_port.filter(|stream| stream.set_nonblocking(false).is_ok()) {
            let address = address.clone();
            answer_one(stream, &mut workers, shared, move |stream, shared| {
                handle_connection(stream, &address, shared);
            });
        }
        if let Some(stream) = at_socket.filter(|stream| stream.set_nonblocking(false).is_ok()) {
            answer_one(stream, &mut workers, shared, |stream, shared| {
                handle_socket(stream, shared)
            });
        }
    }
    for worker in workers {
        let _ = worker.join();
    }
}

/// Has one connection answered by a worker of its own, if there is room.
fn answer_one<S: FromJob + 'static>(
    mut stream: S,
    workers: &mut Vec<JoinHandle<()>>,
    shared: &Arc<Shared>,
    handle: impl FnOnce(S, &Shared) + Send + 'static,
) {
    workers.retain(|worker| !worker.is_finished());
    if Instant::now() >= shared.deadline || workers.len() >= MOST_ASKING + MOST_TUNNELS {
        let _ = write_http_error(&mut stream, 503, "Service Unavailable", "not now");
        return;
    }
    let shared = Arc::clone(shared);
    if let Ok(worker) = thread::Builder::new()
        .name("egress-worker".into())
        .spawn(move || handle(stream, &shared))
    {
        workers.push(worker);
    }
}

struct ParsedHead {
    method: String,
    target: String,
    headers: Vec<(String, String)>,
    leftover: Vec<u8>,
}

fn header_value<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .find(|(k, _)| k.eq_ignore_ascii_case(name))
        .map(|(_, v)| v.as_str())
}

/// Reads what is asked. `until` is for all of it, not for each part: or a
/// byte now and then would keep a place here for as long as the job runs.
fn read_head(stream: &mut impl FromJob, until: Instant) -> Result<ParsedHead, (u16, &'static str, &'static str)> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 4096];
    let end = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if buf.len() >= LONGEST_HEAD {
            return Err((431, "Request Header Fields Too Large", "request headers too large"));
        }
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() {
            return Err((408, "Request Timeout", "timed out"));
        }
        stream.read_for(wait);
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => return Err((400, "Bad Request", "incomplete request")),
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    };
    parse_head(&buf, end)
}

fn parse_head(buf: &[u8], end: usize) -> Result<ParsedHead, (u16, &'static str, &'static str)> {
    let head = std::str::from_utf8(&buf[..end]).map_err(|_| (400, "Bad Request", "non-utf8 headers"))?;
    let mut lines = head.split("\r\n");
    // A line break by itself, or any other control character, would be read
    // as the end of a line by whoever this is sent on to.
    if head
        .split("\r\n")
        .any(|line| line.bytes().any(|b| (b < 0x20 && b != b'\t') || b == 0x7f))
    {
        return Err((400, "Bad Request", "control characters in the request"));
    }
    let first = lines.next().ok_or((400, "Bad Request", "missing request line"))?;
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(version), None) = (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err((400, "Bad Request", "malformed request line"));
    };
    if first.contains('\t') {
        return Err((400, "Bad Request", "malformed request line"));
    }
    if !matches!(version, "HTTP/1.0" | "HTTP/1.1") {
        return Err((505, "HTTP Version Not Supported", "unsupported HTTP version"));
    }
    let mut headers = Vec::new();
    let mut seen_unique = BTreeSet::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            return Err((400, "Bad Request", "malformed header"));
        };
        if name.is_empty() || name.bytes().any(|b| b.is_ascii_whitespace() || b.is_ascii_control()) {
            return Err((400, "Bad Request", "invalid header name"));
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "host" | "content-length" | "transfer-encoding" | "proxy-authorization" | "authorization" | "x-api-key"
        ) && !seen_unique.insert(lower)
        {
            return Err((400, "Bad Request", "duplicate critical header"));
        }
        headers.push((name.trim().to_string(), value.trim().to_string()));
    }
    let leftover = buf[end + 4..].to_vec();
    Ok(ParsedHead {
        method: method.to_string(),
        target: target.to_string(),
        headers,
        leftover,
    })
}

/// The connections of one that asks here, shut when the run is over, so
/// that nothing waits on them after it.
struct Open<'a>(&'a Shared, u64);

impl Open<'_> {
    fn add(&self, stream: &impl Shut) {
        if let Some(stream) = stream.another() {
            let mut open = self.0.open.lock().unwrap_or_else(PoisonError::into_inner);
            // one that came as the run ended is shut here, not kept
            if self.0.over.load(Ordering::SeqCst) {
                stream.shut();
            }
            open.entry(self.1).or_default().push(stream);
        }
    }
}

impl Drop for Open<'_> {
    fn drop(&mut self) {
        self.0
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.1);
    }
}

/// What whoever connected asks, if there is a place for it and it says all
/// of it in time.
fn asked<'a>(stream: &mut impl FromJob, shared: &'a Shared) -> Option<(Place<'a>, Open<'a>, ParsedHead)> {
    let Some(asking) = Place::take(&shared.asking, MOST_ASKING) else {
        let _ = write_http_error(stream, 503, "Service Unavailable", "too many are asking at once");
        return None;
    };
    let open = Open(shared, shared.opened.fetch_add(1, Ordering::Relaxed));
    open.add(stream);
    let until = shared.deadline.min(Instant::now() + TO_ASK);
    match read_head(stream, until) {
        Ok(head) => Some((asking, open, head)),
        Err((status, reason, msg)) => {
            let _ = write_http_error(stream, status, reason, msg);
            None
        }
    }
}

fn handle_connection(mut stream: TcpStream, address: &str, shared: &Shared) {
    let Some((asking, open, head)) = asked(&mut stream, shared) else {
        return;
    };
    if head.method.eq_ignore_ascii_case("CONNECT") {
        handle_connect(stream, head, shared, &open, asking);
    } else {
        keyed::answer(&mut stream, head, keyed::Via::Port, address, shared, &open, asking);
        stream.end();
    }
}

fn handle_socket(mut stream: UnixStream, shared: &Shared) {
    if let Some((asking, open, head)) = asked(&mut stream, shared) {
        keyed::answer(&mut stream, head, keyed::Via::Socket, "", shared, &open, asking);
        stream.end();
    }
}

/// Whether what a program sent as `Proxy-Authorization` is this job's word.
/// The scheme's name is in either case, as HTTP has it: curl writes `Basic`,
/// and pipe's library writes `basic`, which was refused until 2026-12-23,
/// so that no job reached the board with the real pipe.
fn is_the_jobs(sent: &str, expected: &str) -> bool {
    let (scheme, word) = sent.trim().split_once(' ').unwrap_or(("", ""));
    scheme.eq_ignore_ascii_case("basic") && crypto::same_bytes(word.trim().as_bytes(), expected.as_bytes())
}

fn handle_connect(mut job: TcpStream, head: ParsedHead, shared: &Shared, open: &Open<'_>, asking: Place<'_>) {
    let auth = header_value(&head.headers, "proxy-authorization").unwrap_or("");
    if !is_the_jobs(auth, &shared.expected_proxy_auth) {
        let _ = write_http_response(
            &mut job,
            407,
            "Proxy Authentication Required",
            &[("Proxy-Authenticate", "Basic realm=\"pipeos\"")],
            b"proxy authentication required\n",
        );
        return;
    }
    // it has the run's word: from here it counts among the run's own
    drop(asking);
    if shared.used_bytes.load(Ordering::Relaxed) >= shared.max_bytes {
        let _ = write_http_error(&mut job, 403, "Forbidden", USED_UP);
        return;
    }
    let Some(_tunnel) = Place::take(&shared.tunnels, MOST_TUNNELS) else {
        let _ = write_http_error(&mut job, 503, "Service Unavailable", "too many sites at once");
        return;
    };
    let Some((raw_host, raw_port)) = head.target.rsplit_once(':') else {
        let _ = write_http_error(&mut job, 400, "Bad Request", "CONNECT target needs host:port");
        return;
    };
    let Ok(port) = raw_port.parse::<u16>() else {
        let _ = write_http_error(&mut job, 400, "Bad Request", "invalid port");
        return;
    };
    let host = raw_host.trim().to_ascii_lowercase();
    if port != 443 && !shared.test.allow_loopback {
        shared.record_blocked(format!("{host}:{port} (port refused)"));
        let _ = write_http_error(&mut job, 403, "Forbidden", "only port 443 is permitted");
        return;
    }
    if !host_is_allowlisted(&host, &shared.policy) {
        shared.record_blocked(host);
        let _ = write_http_error(&mut job, 403, "Forbidden", "site not on allowlist");
        return;
    }
    let addr = match resolve_checked(&host, port, shared) {
        Ok(addr) => addr,
        Err(msg) => {
            let _ = write_http_error(&mut job, 403, "Forbidden", &msg);
            return;
        }
    };
    let Ok(mut upstream) = TcpStream::connect_timeout(&addr, Duration::from_secs(10)) else {
        let _ = write_http_error(&mut job, 502, "Bad Gateway", "upstream connection failed");
        return;
    };
    open.add(&upstream);
    if job.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n").is_err() || job.flush().is_err() {
        return;
    }
    // The job's first message names the site it means to speak to, in the
    // clear. It must be the site the tunnel was asked for: at one address
    // there can be many sites, and only one of them was allowed.
    let first = match first_record(&mut job, head.leftover, shared.deadline.min(Instant::now() + TO_ASK)) {
        Some(first) => first,
        None => {
            shared.record_blocked(format!("{host} (not TLS)"));
            return;
        }
    };
    let whole = 5 + usize::from(u16::from_be_bytes([first[3], first[4]]));
    let Ok(named) = named_site(&first[5..whole]) else {
        shared.record_blocked(format!("{host} (a hello that cannot be read whole)"));
        return;
    };
    let is_address = host.parse::<Ipv4Addr>().is_ok();
    if named.as_deref() != Some(host.as_str()) && !(is_address && named.is_none()) {
        shared.record_blocked(format!("{host} (another site was named inside)"));
        return;
    }
    // From here either side may be silent for as long as the run lasts: an
    // answer that takes a minute is an answer. The end of the run shuts both.
    for side in [&job, &upstream] {
        let _ = side.set_read_timeout(None);
        let _ = side.set_write_timeout(None);
    }
    if !shared.take_bytes(first.len() as u64) || upstream.write_all(&first).is_err() {
        return;
    }
    let first_len = first.len() as u64;

    // Pump job -> upstream on a helper thread so the client's ClientHello arrives
    // cleanly even if fragmented, while we inspect the upstream ServerHello before
    // letting any server handshake bytes reach the job.
    let Ok(mut job_read) = job.try_clone() else {
        return;
    };
    let Ok(mut upstream_write) = upstream.try_clone() else {
        return;
    };
    let sent_counter = Arc::new(AtomicU64::new(first_len));
    let sent_clone = Arc::clone(&sent_counter);
    let max_bytes = shared.max_bytes;
    let used_ref = &shared.used_bytes;
    // Use a scoped thread so we can borrow `shared` directly without extra clones!
    let mut bytes_received: u64 = 0;
    let mut blocked_tls: Option<String> = None;

    thread::scope(|scope| {
        let sender = scope.spawn(move || {
            let mut buf = [0u8; 8192];
            while let Ok(n) = job_read.read(&mut buf) {
                if n == 0 {
                    break;
                }
                if !atomic_take(used_ref, max_bytes, n as u64) {
                    let _ = upstream_write.shutdown(Shutdown::Both);
                    break;
                }
                if upstream_write.write_all(&buf[..n]).is_err() {
                    break;
                }
                sent_clone.fetch_add(n as u64, Ordering::Relaxed);
            }
            let _ = upstream_write.shutdown(Shutdown::Write);
        });

        // Inspect the first TLS record (ServerHello) from upstream.
        let mut tls_head = [0u8; 5];
        if upstream.read_exact(&mut tls_head).is_ok() {
            let len = u16::from_be_bytes([tls_head[3], tls_head[4]]) as usize;
            if tls_head[0] != 0x16 || tls_head[1] != 0x03 || len == 0 || len > 16_384 {
                blocked_tls = Some(format!("{host} (non-TLS refused)"));
                let _ = upstream.shutdown(Shutdown::Both);
                let _ = job.shutdown(Shutdown::Both);
            } else {
                let mut record = vec![0u8; len];
                if upstream.read_exact(&mut record).is_ok() {
                    if !shared.policy.allow_tls12 && !is_tls13_server_hello(&record) {
                        blocked_tls = Some(format!("{host}{}", door::OLDER_REFUSED));
                        let _ = upstream.shutdown(Shutdown::Both);
                        let _ = job.shutdown(Shutdown::Both);
                    } else if shared.take_bytes((5 + len) as u64)
                        && job.write_all(&tls_head).is_ok()
                        && job.write_all(&record).is_ok()
                    {
                        bytes_received += (5 + len) as u64;
                        let mut buf = [0u8; 8192];
                        while let Ok(n) = upstream.read(&mut buf) {
                            if n == 0 || !shared.take_bytes(n as u64) || job.write_all(&buf[..n]).is_err() {
                                break;
                            }
                            bytes_received += n as u64;
                        }
                    }
                }
            }
        }
        let _ = job.shutdown(Shutdown::Both);
        let _ = upstream.shutdown(Shutdown::Both);
        let _ = sender.join();
    });

    if let Some(reason) = blocked_tls {
        shared.record_blocked(reason);
    } else {
        let bytes_sent = sent_counter.load(Ordering::Relaxed);
        shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .record_allowed(&host, bytes_sent, bytes_received);
    }
}

/// Validates and normalizes an allowed destination host pattern.
///
/// Rejects IP literals unless `allow_lan` is true and the IP is RFC1918,
/// rejects `.local` and single-label hostnames unless `allow_lan` is true,
/// and allows at most a single-label leading wildcard (`*.example.com`).
pub fn check_host(host: &str, allow_lan: bool) -> Result<String, String> {
    let host = host.trim().to_ascii_lowercase();
    if host.is_empty() || host.len() > 253 {
        return Err("each site needs a name of 1 to 253 characters".into());
    }
    if host.bytes().any(|b| b.is_ascii_control() || b.is_ascii_whitespace()) || host.contains([':', '/', '@', '?', '#'])
    {
        return Err(format!(
            "'{host}' is not a site name (leave off https://, ports and paths)"
        ));
    }
    if let Ok(ip) = host.parse::<Ipv4Addr>() {
        if !allow_lan {
            return Err(format!(
                "'{host}': use a site's name, or turn on Allow local network for an office address"
            ));
        }
        if !is_rfc1918(ip) {
            return Err(format!(
                "'{host}': only local-network addresses (10/8, 172.16/12, 192.168/16) are allowed by IP"
            ));
        }
        return Ok(host);
    }
    let (wildcard, rest) = match host.strip_prefix("*.") {
        Some(rest) => (true, rest),
        None => (false, host.as_str()),
    };
    if rest.contains('*') {
        return Err(format!("'{host}': '*' may appear only at the beginning as '*.'"));
    }
    let labels: Vec<&str> = rest.split('.').collect();
    if labels.iter().any(|label| !is_dns_label(label)) {
        return Err(format!("'{host}' is not a valid site name"));
    }
    if wildcard && labels.len() < 2 {
        return Err(format!(
            "'{host}': a wildcard must name at least two parts, such as '*.example.com'"
        ));
    }
    let is_local = rest == "localhost"
        || rest.ends_with(".localhost")
        || rest == "local"
        || rest.ends_with(".local")
        || labels.len() == 1;
    if rest == "localhost" || rest.ends_with(".localhost") || rest == "box.invalid" {
        return Err(format!("'{host}' cannot be allowed"));
    }
    if is_local && !allow_lan {
        return Err(format!(
            "'{host}' is a local-network name: turn on Allow local network first"
        ));
    }
    if !is_local && labels.last().is_some_and(|tld| tld.bytes().all(|b| b.is_ascii_digit())) {
        return Err(format!("'{host}' is not a valid site name"));
    }
    Ok(host)
}

/// Whether `host` requires `allow_lan` to be enabled on a job.
#[must_use]
pub fn host_requires_lan(host: &str) -> bool {
    door::in_the_office(host)
}

/// Whether `ip` is an RFC1918 private IPv4 address.
#[must_use]
pub fn is_rfc1918(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    o[0] == 10 || (o[0] == 172 && (16..=31).contains(&o[1])) || (o[0] == 192 && o[1] == 168)
}

/// Whether `target_host` satisfies the allowlist `pattern`.
#[must_use]
pub fn host_matches(pattern: &str, target_host: &str) -> bool {
    let pattern = pattern.to_ascii_lowercase();
    let target = target_host.to_ascii_lowercase();
    if pattern == target {
        return true;
    }
    if let Some(suffix) = pattern.strip_prefix('*') {
        // suffix starts with '.'
        if let Some(prefix) = target.strip_suffix(suffix) {
            return !prefix.is_empty() && !prefix.contains('.');
        }
    }
    false
}

fn is_dns_label(label: &str) -> bool {
    (1..=63).contains(&label.len())
        && label
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !label.starts_with('-')
        && !label.ends_with('-')
}

fn host_is_allowlisted(host: &str, policy: &EgressPolicy) -> bool {
    policy.hosts.iter().any(|pattern| host_matches(pattern, host))
}

/// The address to connect to for `host`, when every address its name leads
/// to may be reached. The one checked is the one connected to: the name is
/// not asked for a second time.
fn resolve_checked(host: &str, port: u16, shared: &Shared) -> Result<SocketAddr, String> {
    let found: Vec<IpAddr> = if let Some(ip) = shared.test.host_overrides.get(host) {
        vec![*ip]
    } else if let Ok(ip) = host.parse::<Ipv4Addr>() {
        vec![IpAddr::V4(ip)]
    } else {
        let Ok(found) = (host, port).to_socket_addrs() else {
            shared.record_blocked(format!("{host} (no such name)"));
            return Err("the site's name is not known".into());
        };
        // IPv4 alone, as the rest of the box
        found.map(|addr| addr.ip()).filter(IpAddr::is_ipv4).collect()
    };
    let Some(first) = found.first() else {
        shared.record_blocked(format!("{host} (no address)"));
        return Err("the site has no address".into());
    };
    // An address in the office is for a site that is itself in the office,
    // and only when an Owner allowed that for this job: the name of a site
    // outside can be made to lead anywhere by whoever keeps the name.
    let private = shared.policy.allow_lan && (host_requires_lan(host) || host.parse::<Ipv4Addr>().is_ok());
    let mine = |ip: &IpAddr| !shared.test.allow_loopback && is_this_box(*ip);
    if found
        .iter()
        .any(|ip| !is_allowed_ip(*ip, private, shared.test.allow_loopback) || mine(ip))
    {
        shared.record_blocked(format!("{host} (an address that is not reached)"));
        return Err("the site's address is local, or this box's own".into());
    }
    Ok(SocketAddr::new(*first, port))
}

/// Whether `ip` is an address of this box, which no job is let through to:
/// the dashboard and the other boxes' links listen there. An address is
/// this box's when a socket can be given it.
fn is_this_box(ip: IpAddr) -> bool {
    std::net::UdpSocket::bind((ip, 0)).is_ok()
}

/// Whether the proxy connects to `ip`: `private` for the office's own
/// ranges (10/8, 172.16/12, 192.168/16), `allow_loopback` for the tests.
#[must_use]
pub fn is_allowed_ip(ip: IpAddr, private: bool, allow_loopback: bool) -> bool {
    let IpAddr::V4(v4) = ip else {
        return false;
    };
    if allow_loopback && v4.is_loopback() {
        return true;
    }
    let o = v4.octets();
    if v4.is_loopback()
        || v4.is_link_local()
        || v4.is_multicast()
        // "this network", 0.0.0.0/8
        || o[0] == 0
        // shared between a provider and its customers, 100.64.0.0/10
        || (o[0] == 100 && (64..=127).contains(&o[1]))
        // kept for protocols, 192.0.0.0/24
        || (o[0] == 192 && o[1] == 0 && o[2] == 0)
        // kept for measuring, 198.18.0.0/15
        || (o[0] == 198 && (18..=19).contains(&o[1]))
        // kept, and broadcast, 240.0.0.0/4
        || o[0] >= 240
    {
        return false;
    }
    if is_rfc1918(v4) {
        return private;
    }
    true
}

/// Reads the first TLS record a job sends, which holds its hello: `had` and
/// what more is needed. Nothing if it is not one, or does not come whole.
fn first_record(job: &mut TcpStream, had: Vec<u8>, until: Instant) -> Option<Vec<u8>> {
    let mut got = had;
    let mut chunk = [0u8; 4096];
    loop {
        if got.len() >= 5 {
            let len = usize::from(u16::from_be_bytes([got[3], got[4]]));
            if got[0] != 0x16 || got[1] != 0x03 || len == 0 || len > 16_384 {
                return None;
            }
            if got.len() >= 5 + len {
                return Some(got);
            }
        }
        let wait = until.saturating_duration_since(Instant::now());
        if wait.is_zero() || job.set_read_timeout(Some(wait)).is_err() {
            return None;
        }
        match job.read(&mut chunk) {
            Ok(0) | Err(_) => return None,
            Ok(n) => got.extend_from_slice(&chunk[..n]),
        }
    }
}

/// The first `count` bytes of `from`, which is then what follows them.
fn take<'a>(from: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
    let (taken, rest) = from.split_at_checked(count)?;
    *from = rest;
    Some(taken)
}

fn take_sized<'a>(from: &mut &'a [u8], size_bytes: usize) -> Option<&'a [u8]> {
    let size = take(from, size_bytes)?
        .iter()
        .fold(0usize, |size, byte| size << 8 | usize::from(*byte));
    take(from, size)
}

/// The site a TLS client hello names (RFC 6066, section 3), in small
/// letters; none when it names none. `record` is what the first record
/// holds, and the hello must be whole in it: of one that goes on in a
/// second record the site would read a name that is not seen here. Refused
/// too is a hello with a second, encrypted hello inside (ECH), whose name
/// nobody on the way can read.
fn named_site(record: &[u8]) -> Result<Option<String>, ()> {
    let mut after = record;
    if take(&mut after, 1).ok_or(())? != [0x01] {
        return Err(());
    }
    let mut rest = take_sized(&mut after, 3).ok_or(())?;
    if !after.is_empty() {
        return Err(());
    }
    // the version, the random number
    take(&mut rest, 2 + 32).ok_or(())?;
    take_sized(&mut rest, 1).ok_or(())?; // the session
    take_sized(&mut rest, 2).ok_or(())?; // the cipher suites
    take_sized(&mut rest, 1).ok_or(())?; // compression
    let mut extensions = take_sized(&mut rest, 2).ok_or(())?;
    let mut named = None;
    while !extensions.is_empty() {
        let kind = take(&mut extensions, 2).ok_or(())?;
        let mut inside = take_sized(&mut extensions, 2).ok_or(())?;
        match kind {
            [0xfe, 0x0d] => return Err(()),
            [0, 0] if named.is_none() => {
                let mut names = take_sized(&mut inside, 2).ok_or(())?;
                if take(&mut names, 1).ok_or(())? != [0] {
                    return Err(());
                }
                let name = take_sized(&mut names, 2).ok_or(())?;
                named = Some(std::str::from_utf8(name).map_err(drop)?.to_ascii_lowercase());
            }
            [0, 0] => return Err(()),
            _ => {}
        }
    }
    Ok(named)
}

/// Checks whether a TLS Handshake record payload begins with a TLS 1.3 `ServerHello`.
#[must_use]
pub fn is_tls13_server_hello(record: &[u8]) -> bool {
    if record.len() < 42 || record[0] != 0x02 {
        return false;
    }
    let sid_len = usize::from(record[38]);
    let cipher_at = 39 + sid_len;
    if record.len() < cipher_at + 2 {
        return false;
    }
    // TLS 1.3 cipher suites are all in 0x13xx (RFC 8446 Appendix B.4).
    record[cipher_at] == 0x13
}

/// Takes `amount` of what a run may send and fetch. The first that does not
/// fit takes all that is left, so that what asks next is told why.
fn atomic_take(used: &AtomicU64, limit: u64, amount: u64) -> bool {
    let fits = |cur: u64| cur.checked_add(amount).filter(|next| *next <= limit);
    let took = used.try_update(Ordering::Relaxed, Ordering::Relaxed, fits).is_ok();
    if !took {
        used.store(limit, Ordering::Relaxed);
    }
    took
}

fn write_http_error(stream: &mut impl Write, status: u16, reason: &str, message: &str) -> io::Result<()> {
    let body = format!("{message}\n");
    write_http_response(stream, status, reason, &[], body.as_bytes())
}

fn write_http_response(
    stream: &mut impl Write,
    status: u16,
    reason: &str,
    extra: &[(&str, &str)],
    body: &[u8],
) -> io::Result<()> {
    let mut head = format!("HTTP/1.1 {status} {reason}\r\n");
    if !extra.iter().any(|(name, _)| name.eq_ignore_ascii_case("content-type")) {
        head += "Content-Type: text/plain; charset=utf-8\r\n";
    }
    for (k, v) in extra {
        head += &format!("{k}: {v}\r\n");
    }
    head += &format!("Content-Length: {}\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(body)?;
    stream.flush()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(chunk.get(1).copied().unwrap_or(0));
        let b2 = u32::from(chunk.get(2).copied().unwrap_or(0));
        let bits = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(TABLE[((bits >> 18) & 63) as usize]));
        out.push(char::from(TABLE[((bits >> 12) & 63) as usize]));
        out.push(if chunk.len() > 1 {
            char::from(TABLE[((bits >> 6) & 63) as usize])
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            char::from(TABLE[(bits & 63) as usize])
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_jobs_word_is_taken_with_the_scheme_in_either_case_and_no_other_word_is() {
        assert!(super::is_the_jobs("Basic am9iOng=", "am9iOng="));
        assert!(super::is_the_jobs("basic am9iOng=", "am9iOng="));
        assert!(!super::is_the_jobs("basic am9iOnk=", "am9iOng="));
        assert!(!super::is_the_jobs("Bearer am9iOng=", "am9iOng="));
        assert!(!super::is_the_jobs("", "am9iOng="));
    }

    use super::*;

    #[test]
    fn what_does_not_fit_in_a_runs_limit_uses_it_up() {
        let used = AtomicU64::new(0);
        assert!(atomic_take(&used, 100, 60));
        assert!(!atomic_take(&used, 100, 60));
        assert_eq!(used.load(Ordering::Relaxed), 100);
    }

    /// A client hello as a record, naming `site` or no site.
    fn hello_for(site: Option<&str>) -> Vec<u8> {
        let mut extensions = vec![0, 43, 0, 3, 2, 3, 4];
        if let Some(site) = site {
            let name = site.as_bytes();
            let sized = |bytes: usize| u16::try_from(bytes).unwrap().to_be_bytes();
            extensions.extend([0, 0]);
            extensions.extend(sized(name.len() + 5));
            extensions.extend(sized(name.len() + 3));
            extensions.push(0);
            extensions.extend(sized(name.len()));
            extensions.extend(name);
        }
        let mut body = vec![3, 3];
        body.extend([7; 32]);
        body.extend([0, 0, 2, 0x13, 0x01, 1, 0]);
        body.extend(u16::try_from(extensions.len()).unwrap().to_be_bytes());
        body.extend(extensions);
        let mut record = vec![0x16, 3, 1];
        record.extend(u16::try_from(body.len() + 4).unwrap().to_be_bytes());
        record.extend([1, 0]);
        record.extend(u16::try_from(body.len()).unwrap().to_be_bytes());
        record.extend(body);
        record
    }

    #[test]
    fn the_site_a_hello_names_is_read_only_from_a_hello_that_is_whole_and_open() {
        let hello = hello_for(Some("API.example"));
        assert_eq!(named_site(&hello[5..]), Ok(Some("api.example".into())));
        assert_eq!(named_site(&hello_for(None)[5..]), Ok(None));
        for cut in 5..hello.len() - 1 {
            assert_eq!(named_site(&hello[5..cut]), Err(()), "cut at {cut}");
        }
        // one that goes on in a second record, whose five bytes would be
        // read here as part of the hello
        let mut split = hello[5..40].to_vec();
        split.extend([0x16, 3, 1, 0, 9]);
        split.extend(&hello[40..]);
        assert_eq!(named_site(&split), Err(()));
        // an encrypted hello inside: the last extension made that kind
        let mut hidden = hello_for(Some("api.example"));
        let kind = hidden.len() - "api.example".len() - 9;
        hidden[kind..kind + 2].copy_from_slice(&[0xfe, 0x0d]);
        assert_eq!(named_site(&hidden[5..]), Err(()));
    }

    #[test]
    fn a_tunnel_is_for_the_site_it_was_asked_for_and_waits_for_a_slow_answer() {
        // a site that takes its time, then answers as TLS 1.3 does
        let site = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = site.local_addr().unwrap().port();
        let answers = thread::spawn(move || {
            // the first is connected to and then told nothing
            for (mut stream, _) in site.incoming().take(2).flatten().map(|stream| (stream, ())) {
                let mut hello = [0u8; 512];
                if stream.read(&mut hello).unwrap_or(0) == 0 {
                    continue;
                }
                thread::sleep(Duration::from_millis(300));
                let mut answer = vec![0x16, 3, 3, 0, 44, 0x02];
                answer.resize(49, 0);
                answer[44] = 0x13;
                answer[45] = 0x01;
                answer.extend(b"pong");
                let _ = stream.write_all(&answer);
            }
        });
        let mut overrides = BTreeMap::new();
        overrides.insert("api.example".to_string(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        let policy = EgressPolicy {
            hosts: vec!["api.example".into()],
            ..EgressPolicy::default()
        };
        let test = TestOptions {
            allow_loopback: true,
            host_overrides: overrides,
            ..TestOptions::default()
        };
        let port_of_its_own = TcpListener::bind("127.0.0.1:0").unwrap();
        let until = Instant::now() + Duration::from_secs(15);
        let proxy = RunningProxy::start(port_of_its_own, policy, until, test, None).unwrap();
        let word = proxy.env_vars()[0].1.clone();
        let word = word
            .trim_start_matches("http://")
            .split('@')
            .next()
            .unwrap()
            .to_string();
        let ask = |hello: Vec<u8>| {
            let mut stream = TcpStream::connect(proxy.addr).unwrap();
            let auth = base64_encode(word.as_bytes());
            write!(
                stream,
                "CONNECT api.example:{port} HTTP/1.1\r\nProxy-Authorization: Basic {auth}\r\n\r\n"
            )
            .unwrap();
            stream.write_all(&hello).unwrap();
            let mut back = Vec::new();
            let _ = stream.read_to_end(&mut back);
            String::from_utf8_lossy(&back).into_owned()
        };
        // another site named inside the tunnel: nothing goes on
        let refused = ask(hello_for(Some("other.example")));
        assert!(!refused.contains("pong"), "{refused}");
        let through = ask(hello_for(Some("api.example")));
        assert!(through.ends_with("pong"), "{through}");
        answers.join().unwrap();
        let summary = proxy.finish();
        assert!(summary.blocked.iter().any(|what| what.contains("another site")));
        assert_eq!(summary.allowed.len(), 1);
    }

    #[test]
    fn a_request_with_a_line_break_or_control_character_inside_a_line_is_not_read() {
        let parse = |text: &str| {
            let end = text.find("\r\n\r\n").unwrap();
            parse_head(text.as_bytes(), end).map(|head| head.target)
        };
        assert_eq!(
            parse("CONNECT api.example:443 HTTP/1.1\r\nHost: api.example:443\r\n\r\n").unwrap(),
            "api.example:443"
        );
        for bad in [
            "CONNECT api.example:443 HTTP/1.1\r\nX: a\nHost: other.example\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nX: a\rb\r\n\r\n",
            "CONNECT api.example:443\nX:y HTTP/1.1\r\nHost: h\r\n\r\n",
            "CONNECT api.example:443\t HTTP/1.1\r\nHost: h\r\n\r\n",
            "CONNECT api.example:443 HTTP/1.1\r\nX: a\u{0}b\r\n\r\n",
        ] {
            assert!(parse(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn only_public_addresses_are_reached_and_the_offices_own_when_that_is_allowed() {
        let pub_ip: IpAddr = "198.51.100.2".parse().unwrap();
        let lan_10: IpAddr = "10.0.1.5".parse().unwrap();
        let lan_172: IpAddr = "172.16.4.8".parse().unwrap();
        let lan_192: IpAddr = "192.168.1.20".parse().unwrap();
        let lo: IpAddr = "127.0.0.1".parse().unwrap();
        let meta: IpAddr = "169.254.169.254".parse().unwrap();
        let cgnat: IpAddr = "100.64.0.1".parse().unwrap();
        let v6: IpAddr = "::1".parse().unwrap();

        assert!(is_allowed_ip(pub_ip, false, false));
        assert!(!is_allowed_ip(lan_10, false, false));
        assert!(!is_allowed_ip(lan_172, false, false));
        assert!(!is_allowed_ip(lan_192, false, false));
        assert!(!is_allowed_ip(lo, true, false));
        assert!(!is_allowed_ip(meta, true, false));
        assert!(!is_allowed_ip(cgnat, true, false));
        assert!(!is_allowed_ip(v6, true, true));
        for kept in ["0.1.2.3", "192.0.0.8", "198.18.0.1", "198.19.255.1", "255.255.255.255"] {
            assert!(!is_allowed_ip(kept.parse().unwrap(), true, false), "{kept}");
        }

        assert!(is_allowed_ip(lan_10, true, false));
        assert!(is_allowed_ip(lan_172, true, false));
        assert!(is_allowed_ip(lan_192, true, false));
        assert!(is_allowed_ip(lo, false, true));
    }

    #[test]
    fn tls_server_hello_distinguishes_tls13_from_tls12() {
        let hello_with_cipher = |hi: u8, lo: u8| {
            let mut rec = vec![0u8; 44];
            rec[0] = 0x02; // ServerHello
            rec[38] = 0; // session_id_len = 0
            rec[39] = hi;
            rec[40] = lo;
            rec
        };
        assert!(is_tls13_server_hello(&hello_with_cipher(0x13, 0x01)));
        assert!(is_tls13_server_hello(&hello_with_cipher(0x13, 0x02)));
        assert!(!is_tls13_server_hello(&hello_with_cipher(0xc0, 0x2f)));
        assert!(!is_tls13_server_hello(&[0x01, 0x00]));
    }
}
