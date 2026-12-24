//! The door between the two programs.
//!
//! `pipeos` runs without privilege. Anything that needs root is done by
//! `pipeosd`, and only when asked through this door. The list of things that
//! can be asked is [`Request`]: it is fixed at build time, and `pipeosd`
//! refuses anything that is not on it.
//!
//! One request and one answer per connection, each a single line of JSON
//! ending in a newline, over a local socket.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Where `pipeosd` listens unless told otherwise.
pub const DEFAULT_SOCKET: &str = "/run/pipeos/door.sock";

/// The largest request or answer, in bytes, newline included. A longer line
/// is refused without being parsed.
pub const MAX_FRAME: usize = 256 * 1024;

/// How long either side waits for the other before giving up.
pub const TIMEOUT: Duration = Duration::from_secs(5);

/// How long working on a password may take. It is made slow to work out on
/// purpose, and a slow or busy box needs more than [`TIMEOUT`] for it: one
/// that did could not be given its first Owner (2026-12-21).
pub const PASSWORD_LIMIT: Duration = Duration::from_secs(60);

/// How long the health verdict may take. A check that has not finished by
/// then has failed. Whoever asks for the verdict waits this long and
/// [`TIMEOUT`] more.
pub const HEALTH_LIMIT: Duration = Duration::from_secs(30);

/// How long writing an image to a slot and reading it back may take. A slow
/// stick needs minutes for it.
pub const UPDATE_LIMIT: Duration = Duration::from_secs(30 * 60);

/// How long a job may run. Then it is stopped.
pub const JOB_LIMIT: Duration = Duration::from_secs(10 * 60);

/// Default outbound data limit for one job run, in bytes (50 MB).
pub const DEFAULT_EGRESS_MAX_BYTES: u64 = 50 * 1024 * 1024;

/// What follows a site's name among a run's refusals when the site would
/// protect what is sent only in the older way (TLS 1.2), which the job is not
/// allowed.
pub const OLDER_REFUSED: &str = " (TLS 1.2 refused)";

/// Whether a site's name or address is one in the office, not on the
/// Internet: an address, a name ending in `.local`, or a name of one word.
#[must_use]
pub fn in_the_office(site: &str) -> bool {
    let site = site.trim().to_ascii_lowercase();
    if site.parse::<std::net::Ipv4Addr>().is_ok() {
        return true;
    }
    let rest = site.strip_prefix("*.").unwrap_or(&site);
    rest == "local" || rest.ends_with(".local") || !rest.contains('.')
}

/// How a box found its data volume when it started (#439).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum VolumeState {
    /// Encrypted, and this machine's security chip opened it.
    Encrypted,
    /// Not encrypted: the stick is from before volumes were.
    Plain,
    /// Encrypted, and this machine's chip does not open it: the stick is
    /// from another machine, or the chip was cleared.
    Locked,
    /// New, and not made: the machine has no security chip that works.
    NoChip,
}

impl VolumeState {
    /// Whether the box is without its data volume, so that nothing it is
    /// given would be kept: it waits for a person, and for nothing else.
    #[must_use]
    pub fn is_shut(self) -> bool {
        matches!(self, Self::Locked | Self::NoChip)
    }
}

/// A password or a recovery code on its way through the door. It is not shown
/// where a request or an answer is printed for a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(String);

impl Secret {
    /// Wraps the text.
    #[must_use]
    pub fn new(text: String) -> Self {
        Secret(text)
    }

    /// The text itself.
    #[must_use]
    pub fn text(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Secret")
    }
}

/// What a person may do on this box. The table is the dashboard's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Role {
    /// Everything.
    Owner,
    /// Sees results, approves or rejects them, and asks for jobs.
    Reviewer,
    /// Sees how the box is, and what was published.
    Viewer,
}

/// Someone who may sign in.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    /// The person's name, as they typed it.
    pub name: String,
    /// What they may do.
    pub role: Role,
    /// Another number after each change to the account, so that whoever signed
    /// in before the change is not taken for signed in after it.
    pub change: u64,
    /// The id of the box it was copied from, if it was not made here.
    #[serde(default)]
    pub from: Option<String>,
    /// The ids of the boxes it was copied to from here.
    #[serde(default)]
    pub copied_to: Vec<String>,
}

/// An account on its way to another box of the cluster, when an Owner copies
/// it (`docs/cluster.md` section 8). The password is as it is kept: not the
/// one that is typed, and enough to guess at it without being counted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccountCopy {
    /// The person's name.
    pub name: String,
    /// What they may do.
    pub role: Role,
    /// Their password, as it is kept.
    pub password: Secret,
}

/// An account another box copied, and the id of that box.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Copied {
    /// The box it was made on.
    pub from: String,
    /// The account as that box has it.
    pub account: AccountCopy,
}

/// A box that was taken out of the cluster, and what it was given
/// (`docs/cluster.md` section 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TakenOut {
    /// Its id.
    pub id: String,
    /// What it went by.
    pub name: String,
    /// When it was taken out, in seconds since 1970.
    pub at: u64,
    /// The names of the accounts that were copied to it.
    pub accounts: Vec<String>,
    /// The names of the keys it was given.
    pub keys: Vec<String>,
}

/// When a job runs: at one time, on some days of the week.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct When {
    /// The days, 0 for Monday to 6 for Sunday.
    pub days: Vec<u8>,
    /// The hour there, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// Where: a time zone, such as `Europe/London`.
    pub zone: String,
}

/// What a job may reach on the network.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgressPolicy {
    /// Allowed destination hostnames (or RFC1918 addresses when `allow_lan` is true).
    /// Empty means the job has no network access.
    #[serde(default)]
    pub hosts: Vec<String>,
    /// Maximum outbound and inbound bytes allowed per run, if set.
    #[serde(default)]
    pub max_bytes: Option<u64>,
    /// Whether an Owner approved reaching RFC1918 addresses on the local network.
    #[serde(default)]
    pub allow_lan: bool,
    /// Whether an Owner approved falling back to TLS 1.2 when a site lacks TLS 1.3.
    #[serde(default)]
    pub allow_tls12: bool,
}

/// Outbound traffic counted for one destination host during a job run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HostTraffic {
    /// The destination hostname.
    pub host: String,
    /// Number of allowed requests or tunnels opened.
    pub requests: u32,
    /// Bytes sent to the upstream host.
    pub bytes_sent: u64,
    /// Bytes received from the upstream host.
    pub bytes_received: u64,
}

/// The name under which the sites of a run are counted together, when it
/// reached more than are kept each by name.
pub const OTHER_SITES: &str = "other sites";

/// What one run of a job did on the network, as the box counted it: the
/// job has no hand in it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EgressSummary {
    /// Per-host traffic counts for allowed requests.
    #[serde(default)]
    pub allowed: Vec<HostTraffic>,
    /// What it asked for and was refused, each with why.
    #[serde(default)]
    pub blocked: Vec<String>,
}

impl EgressSummary {
    /// Whether the run asked for nothing on the network.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.allowed.is_empty() && self.blocked.is_empty()
    }
}

/// What one box says of a job of its own to the others of its cluster.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ListedJob {
    /// Its name.
    pub name: String,
    /// When it runs next, if it runs by itself.
    pub next: Option<String>,
    /// Whether it runs at this moment.
    pub running: bool,
}

/// Who somebody is across the boxes of a cluster: a copied account has the
/// same name on each, and was made on the same box. Two accounts made apart
/// with one name are two people.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Person {
    /// Their name, as that box has it.
    pub name: String,
    /// The id of the box their account was made on.
    pub made_on: String,
}

/// The jobs a box last said it has.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeardJobs {
    /// When it said so, in seconds since 1970.
    pub at: u64,
    /// Them.
    pub jobs: Vec<ListedJob>,
    /// Who was an Owner there then, and so may be told of them.
    #[serde(default)]
    pub owners: Vec<Person>,
}

/// A job, and how it is getting on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Job {
    /// Its name.
    pub name: String,
    /// When it runs by itself, if it does.
    pub when: Option<When>,
    /// When that is next, as clocks there will say it.
    pub next: Option<String>,
    /// Whether what it leaves is published with nobody looking at it.
    pub trusted: bool,
    /// Whether they are put among the office's files too, once approved.
    pub to_files: bool,
    /// Whether it runs at this moment.
    pub running: bool,
    /// Its last runs that ended, the latest first.
    pub runs: Vec<JobRun>,
    /// The run going on now: when it started, and how long it has taken so
    /// far.
    #[serde(default)]
    pub current: Option<JobRun>,
    /// Where this job may reach on the network, if anywhere.
    #[serde(default)]
    pub egress: EgressPolicy,
    /// Whether the box keeps it running: started again each time it ends.
    #[serde(default)]
    pub kept: bool,
    /// The keys it is handed when it starts, by their names in [`KEYS`].
    #[serde(default)]
    pub keys: Vec<String>,
    /// The keys it waits for, as a person says them: it is handed each, and
    /// the box holds none. It is what the box holds now, not what a run met.
    #[serde(default)]
    pub waits: Vec<String>,
}

/// What a notice is about (#394). Names and nothing else: no key, password
/// or recovery code, and no words from whatever went wrong.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum Noticed {
    /// A job's runs did not work.
    JobFailed {
        /// Its name.
        job: String,
    },
    /// A job waits for a key that the box does not hold.
    KeyWaits {
        /// Its name.
        job: String,
    },
    /// Less than a twentieth of the disk is left.
    DiskFull {},
    /// A version that was tried did not stay.
    Rejected {
        /// Which.
        version: String,
    },
    /// The last backup did not work.
    BackupFailed {},
    /// The clock cannot be right.
    ClockWrong {},
    /// The health check did not pass.
    Unwell {},
    /// Another box of the cluster is not answering.
    Silent {
        /// What the box goes by.
        name: String,
    },
    /// What still needed attention on a day: the daily summary.
    Summary {
        /// What did.
        items: Vec<Noticed>,
        /// How many more there were than are listed.
        more: usize,
    },
}

/// One entry of the list the box keeps of what happened.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Notice {
    /// A higher number was noticed later.
    pub id: u64,
    /// When, in seconds since 1970.
    pub at: u64,
    /// When it was over, or nothing while it goes on.
    pub over: Option<u64>,
    /// What.
    pub what: Noticed,
    /// Why a job did not work, from its history, for an Owner.
    pub why: Option<String>,
}

/// What a number of calls of the assistant used.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Used {
    /// How many calls.
    pub calls: u64,
    /// The tokens the assistant read.
    pub tokens_in: u64,
    /// The tokens it wrote.
    pub tokens_out: u64,
    /// The price the assistant gave, in millionths of a US dollar, of the
    /// calls it gave one for.
    pub price: u64,
    /// The calls it gave no price for, which `price` leaves out.
    pub without_price: u64,
}

/// What one job's calls of the assistant used.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobUsed {
    /// The job's name.
    pub job: String,
    /// The role it had.
    pub role: String,
    /// Its calls of this month.
    pub month: Used,
}

/// Something a person asked the team for (#578).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamAsk {
    /// What the coordinator knows it by.
    pub id: String,
    /// When, in seconds since 1970.
    pub at: u64,
    /// Who asked.
    pub by: String,
    /// What for, in their words.
    pub text: String,
    /// The repository at GitHub it is for, as `owner/name`.
    pub repository: String,
    /// The branch the work starts from and is offered against. Empty: the
    /// repository's main one.
    #[serde(default)]
    pub branch: String,
    /// Whether a person merges what the tester passed, and not the tester.
    #[serde(default)]
    pub person_merges: bool,
}

/// What a person asked for a job to do (#389). It is words to read: nothing
/// in it is run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRequest {
    /// The number the box knows it by.
    pub id: u64,
    /// When, in seconds since 1970.
    pub at: u64,
    /// Who asked.
    pub by: String,
    /// A short name.
    pub name: String,
    /// What it should do, in their words.
    pub words: String,
    /// What an Owner said to it, once one has.
    pub answer: Option<JobAnswer>,
}

/// An Owner's answer to a [`JobRequest`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobAnswer {
    /// Yes or no.
    pub yes: bool,
    /// A few words with it.
    pub words: String,
    /// Who answered.
    pub by: String,
    /// When, in seconds since 1970.
    pub at: u64,
}

/// A script the assistant is asked to write for a job, or to put right
/// (#387): what was asked, and what came of it. It is not a job until an
/// Owner adds it. A box has one at a time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// What the box knows this one by.
    pub id: u64,
    /// The job's name.
    pub name: String,
    /// It is a change to a job that is there, whose last run failed.
    pub fix: bool,
    /// What the job should do, in the Owner's words.
    pub task: String,
    /// What should come out of it.
    pub wanted: String,
    /// The office's files that are sent.
    pub files: Vec<String>,
    /// The sites the assistant may reach besides Claude's.
    pub sites: Vec<String>,
    /// An Owner sent it to the assistant.
    pub sent: bool,
    /// The assistant and the trial are over.
    pub done: bool,
    /// They are going on.
    pub working: bool,
    /// Of a change: the script the job has.
    pub was: String,
    /// Why its last run failed.
    pub why: String,
    /// What that run printed.
    pub printed: String,
    /// What the assistant said of its script.
    pub note: String,
    /// The script, or empty.
    pub script: String,
    /// Why there is none.
    pub problem: Option<String>,
    /// What the trial of the script made.
    pub tried: Option<Trial>,
    /// The sites the assistant asked for and was refused.
    pub asked: Vec<String>,
}

/// One trial of a script: run by the box as a job's run is, without the
/// assistant and with no site allowed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Trial {
    /// Why it did not work, if it did not.
    pub problem: Option<String>,
    /// The end of what it printed.
    pub printed: String,
    /// What it left is in `tried/JOB/RUN`, in the folder of the results, if
    /// it left anything.
    pub run: Option<u64>,
    /// What it asked for on the network and was refused.
    pub refused: Vec<String>,
}

/// A program the box fetches for itself when an Owner turns it on, since
/// pipeOS ships neither (#578).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Program {
    /// The assistant: Claude Code, from Anthropic.
    Claude,
    /// The board the boxes of a team talk on: pipe.
    Pipe,
}

impl Program {
    /// Both.
    pub const ALL: [Program; 2] = [Program::Claude, Program::Pipe];

    /// The name a job runs it by.
    #[must_use]
    pub fn file(self) -> &'static str {
        match self {
            Program::Claude => "claude",
            Program::Pipe => "pipe",
        }
    }

    /// Its folder on the data volume, and what a person turns on.
    #[must_use]
    pub fn folder(self) -> &'static str {
        match self {
            Program::Claude => "assistant",
            Program::Pipe => "board",
        }
    }

    /// The program's own name.
    #[must_use]
    pub fn called(self) -> &'static str {
        match self {
            Program::Claude => "Claude Code",
            Program::Pipe => "pipe",
        }
    }

    /// Who publishes it.
    #[must_use]
    pub fn by(self) -> &'static str {
        match self {
            Program::Claude => "Anthropic",
            Program::Pipe => "pipe",
        }
    }
}

/// The keys a box can hold for jobs: the name a program looks for, and what
/// people call it. A fixed list, so that no name can be one that changes
/// how a program runs, such as `PATH` (#521).
///
/// Claude has two: a key that is paid for by use, and the token of a
/// subscription (`claude setup-token` makes one). A job handed both uses the
/// subscription.
pub const KEYS: [(&str, &str); 4] = [
    ("ANTHROPIC_API_KEY", "Claude"),
    ("CLAUDE_CODE_OAUTH_TOKEN", "Claude subscription"),
    ("GH_TOKEN", "GitHub"),
    ("PIPE_RELAY_TOKEN", "pipe"),
];

/// The name under which a box hands the others a cluster key of pipe's, the
/// way it hands them a key for jobs ([`Request::TakeKey`]). No box keeps
/// it: each shows it to pipe once, and keeps the key pipe gives that box
/// alone as its `PIPE_RELAY_TOKEN`.
pub const PIPE_CLUSTER_SHARED_AS: &str = "PIPE_CLUSTER_KEY";

/// The name under which a box hands the public key for ssh to the other
/// boxes of its cluster, the way it hands them a key for jobs
/// ([`Request::TakeKey`]). It is not a key for jobs, and is in no list of
/// those.
pub const REMOTE_SHARED_AS: &str = "REMOTE_SSH_KEY";

/// How long one run of a job that is kept running may take. Then it is
/// stopped, and started again. A role in a team ends its run by itself
/// within the hour, unless a piece of work it began goes on for longer:
/// what is stopped in the middle is lost.
pub const KEPT_LIMIT: Duration = Duration::from_secs(2 * 60 * 60);

/// How many office files there may be, with those in the bin.
pub const OFFICE_FILES: usize = 500;

/// One line of the file `decisions` beside the results, which `pipeosd`
/// writes and the dashboard reads: who decided what, and when. The fields
/// are in the order of the alphabet, as the lines have had them from the
/// first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    /// The account that decided.
    pub by: String,
    /// What they decided.
    pub did: Decided,
    /// The job's name.
    pub job: String,
    /// The run it was about; none for trusting a job.
    pub run: Option<u64>,
    /// The sites the job may reach from now on, when that is what was
    /// decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sites: Option<Vec<String>>,
    /// In seconds since 1970.
    pub when: u64,
}

/// What somebody decided about a run's results, or about a job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Decided {
    /// The results may be seen.
    #[serde(rename = "approved")]
    Approved,
    /// The results are thrown away.
    #[serde(rename = "rejected")]
    Rejected,
    /// The job's results are published without being asked about.
    #[serde(rename = "trusted")]
    Trusted,
    /// They wait for approval again.
    #[serde(rename = "not trusted")]
    NotTrusted,
    /// What is approved is put among the office's files too.
    #[serde(rename = "to office files")]
    ToFiles,
    /// No longer.
    #[serde(rename = "not to office files")]
    NotToFiles,
    /// The job may reach local-network (RFC1918) addresses.
    #[serde(rename = "lan allowed")]
    LanAllowed,
    /// The job may no longer reach local-network addresses.
    #[serde(rename = "lan blocked")]
    LanBlocked,
    /// The job may fall back to TLS 1.2 for older sites.
    #[serde(rename = "tls12 allowed")]
    Tls12Allowed,
    /// The job requires TLS 1.3 or newer.
    #[serde(rename = "tls12 blocked")]
    Tls12Blocked,
    /// The sites the job may reach were set: [`Decision::sites`].
    #[serde(rename = "sites")]
    Sites,
    /// Old published results of the job were cleared.
    #[serde(rename = "cleared")]
    Cleared,
}

/// One run of a job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JobRun {
    /// When it started, as clocks said where its schedule is.
    pub at: String,
    /// How long it took, in seconds.
    pub seconds: u64,
    /// Why it did not work, if it did not.
    pub problem: Option<String>,
    /// What it did on the network.
    #[serde(default)]
    pub network: EgressSummary,
}

/// A certificate for one name, and its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Certificate {
    /// The name a browser asks for, such as `pipeos.local`.
    pub name: String,
    /// The certificate and the authority that signed it, PEM text.
    pub certificate: String,
    /// The certificate's key, PEM text.
    pub key: Secret,
}

/// The authority that signs for `pipeos.local`, which the boxes of a cluster
/// share (`docs/cluster.md` section 8).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SharedAuthority {
    /// How many came before it. Of two, the boxes take the later one.
    pub number: u64,
    /// Its certificate, PEM text.
    pub certificate: String,
    /// Its key, PEM text.
    pub key: Secret,
}

/// Everything `pipeos` may ask `pipeosd` to do. Adding a line here is how a
/// new privileged action comes to exist, and each one gets a test.
///
/// A request that carries nothing is still written with braces, `Version {}`:
/// that is what makes the parser refuse a field it does not know.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "request", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Request {
    /// Which version of `pipeosd` is running.
    Version {},
    /// What the hardware says it is. The serial number is readable only by
    /// root, which is why this goes through the door.
    HardwareFacts {},
    /// Is this box healthy: one verdict, pass or fail, within
    /// [`HEALTH_LIMIT`]. It is what decides whether a new version is kept.
    Health {},
    /// The box's name, from the saved state.
    Name {},
    /// Update from a file: write the system image in it to the idle slot
    /// of the box's own stick, read it back, set that slot to be tried
    /// once, and restart.
    Update {
        /// The file, as a whole path.
        file: String,
    },
    /// Update to the newest version the box's version list offers, from the
    /// image the asker fetched and left where [`Response::Offer`] says: as
    /// [`Request::Update`], and only if it is the image the list names.
    Install {},
    /// What going back would do, for the Owner to see before saying yes:
    /// the version this box ran before, and what would be lost. Nothing is
    /// changed.
    GoBackPlan {},
    /// Go back to the version this box ran before, in the other slot: set
    /// it to be tried once, and restart.
    GoBack {},
    /// Which version is running, which slot the box starts from, and what
    /// became of the versions that were tried.
    Versions {},
    /// Whether this box can be managed from another computer over ssh, and
    /// with which key.
    Remote {},
    /// Turn that on, for one public key, or off.
    SetRemote {
        /// The public key that may log in, as OpenSSH writes one; `None`
        /// turns it off.
        key: Option<String>,
    },
    /// A page of the box, or a button of one, for whoever manages the box
    /// and has no browser: over ssh, or the box's resident assistant if an
    /// Owner let it. `pipeosd` passes it to the dashboard, which takes the
    /// one who asks for an Owner.
    Page {
        /// The page's path, as `/cluster`.
        path: String,
        /// What its form sends, as a browser encodes it; `None` reads the
        /// page.
        form: Option<String>,
    },
    /// Whether this box's resident assistant may manage the box.
    ResidentManages {},
    /// Let it, or no longer.
    SetResidentManages {
        /// Whether it may.
        on: bool,
    },
    /// Give the box a name, and save it.
    SetName {
        /// The new name.
        name: String,
    },
    /// Give a job what it runs. A new job gets a folder and a user of its
    /// own.
    SetJob {
        /// The job.
        job: String,
        /// The script, whole, with its first line saying what runs it.
        script: String,
        /// It is meant as a new job: refused if there is one with the name.
        #[serde(default)]
        new: bool,
    },
    /// Every job, and where results are.
    Jobs {},
    /// What a job runs.
    Script {
        /// The job.
        job: String,
    },
    /// Have a job run by itself, or no longer.
    SetSchedule {
        /// The job.
        job: String,
        /// When, or never.
        when: Option<When>,
    },
    /// Have what a job leaves published with nobody looking, or no longer.
    SetTrusted {
        /// The job.
        job: String,
        /// Whether.
        trusted: bool,
        /// Who said so.
        by: String,
    },
    /// Have what is approved of a job's results put among the office's files
    /// too, or no longer.
    SetToFiles {
        /// The job.
        job: String,
        /// Whether.
        to_files: bool,
        /// Who said so.
        by: String,
    },
    /// Have the box keep a job running, or no longer, and say which keys
    /// it is handed.
    SetKept {
        /// The job.
        job: String,
        /// Whether it is started again each time it ends.
        kept: bool,
        /// The keys it gets, by their names in [`KEYS`].
        keys: Vec<String>,
        /// Who said so.
        by: String,
    },
    /// Which of [`KEYS`] the box holds. Never what they are.
    Keys {},
    /// Keep a key, in place of the one of that name. It is never given back
    /// to anyone but a job that is handed it.
    SetKey {
        /// One of [`KEYS`].
        name: String,
        /// The key.
        value: Secret,
    },
    /// Forget a key.
    RemoveKey {
        /// One of [`KEYS`].
        name: String,
    },
    /// Keep a key that an Owner typed in on another member for every box,
    /// or with none forget it.
    TakeKey {
        /// The id of the box it came from, which has to be a member.
        from: String,
        /// One of [`KEYS`].
        name: String,
        /// The key.
        value: Option<Secret>,
    },
    /// What this box gave the box `to`, after adding these: names alone,
    /// never a password or a key.
    Given {
        /// The id of the box they were given to.
        to: String,
        /// The names of accounts to add. Empty only asks.
        accounts: Vec<String>,
        /// The names of keys to add: of [`KEYS`], or
        /// [`PIPE_CLUSTER_SHARED_AS`].
        keys: Vec<String>,
    },
    /// An Owner took a box out of the cluster: list what it was given.
    NoteTakenOut {
        /// Which.
        id: String,
        /// What it went by.
        name: String,
    },
    /// The boxes that were taken out and that no Owner is done with.
    TakenOut {},
    /// An Owner is done with one of them.
    TakenOutDone {
        /// Which.
        id: String,
    },
    /// Whether the box has a program it fetches for itself, and which
    /// version.
    Fetched {
        /// Which program.
        program: Program,
    },
    /// Take in the program that was fetched and left where
    /// [`Response::Fetched`] says, if it has this checksum.
    KeepFetched {
        /// Which program.
        program: Program,
        /// Its version, as its publisher names it.
        version: String,
        /// The digest its publisher gives for it, in hexadecimal: SHA-256
        /// for Claude Code, BLAKE3 for pipe.
        checksum: String,
    },
    /// Turn it off: the program is removed.
    RemoveFetched {
        /// Which program.
        program: Program,
    },
    /// Whether the box has its build tools (a C compiler, `make` and
    /// Rust), and which files they are made from (#440).
    BuildTools {},
    /// Take in the files that were fetched and left where
    /// [`Response::BuildTools`] says: every one the list in the image
    /// names, each with the checksum the list gives for it, or nothing.
    KeepBuildTools {},
    /// Turn them off: the tools are removed.
    RemoveBuildTools {},
    /// What the calls of the assistant on this box used and cost.
    Usage {},
    /// Set the sites a job may reach, and how much it may send and receive in a run.
    SetEgress {
        /// The job.
        job: String,
        /// Allowed destination hostnames.
        hosts: Vec<String>,
        /// Optional per-run byte cap.
        max_bytes: Option<u64>,
        /// Who said so.
        by: String,
    },
    /// Allow or block a job from reaching RFC1918 local-network addresses.
    SetJobLan {
        /// The job.
        job: String,
        /// Whether local-network addresses are permitted.
        allow_lan: bool,
        /// Who approved or revoked this.
        by: String,
    },
    /// Allow or block a job from falling back to TLS 1.2.
    SetJobTls12 {
        /// The job.
        job: String,
        /// Whether TLS 1.2 fallback is permitted.
        allow_tls12: bool,
        /// Who approved or revoked this.
        by: String,
    },
    /// Take a job away, with its files. What it published stays.
    RemoveJob {
        /// The job.
        job: String,
    },
    /// Publish what a run left, or throw it away.
    Decide {
        /// The job.
        job: String,
        /// The run: when it started, in seconds since 1970.
        run: u64,
        /// Whether to publish it.
        approve: bool,
        /// Who decided.
        by: String,
    },
    /// Erase what a job published from runs that started before a time.
    /// What waits for approval stays.
    ClearResults {
        /// The job.
        job: String,
        /// In seconds since 1970.
        before: u64,
        /// Who said so.
        by: String,
    },
    /// Write the working set, which is kept in memory, to the stick now.
    /// It is asked for when the box stops; otherwise it happens hourly.
    WriteOut {},
    /// The USB sticks a new stick could be made on: never an internal
    /// drive, nor the stick the box started from.
    Sticks {},
    /// Make a stick with the version that is running: everything on it is
    /// erased.
    MakeStick {
        /// Which, as [`Request::Sticks`] named it. A stick plugged in since
        /// has another name.
        stick: String,
    },
    /// Whether this box can be backed up, how the last backup went, and the
    /// USB drives one could be made on.
    Backup {},
    /// Back the box up to a USB drive, which is given over to backups
    /// whole: what else is on it is erased the first time.
    BackUp {
        /// Which, as [`Request::Backup`] named it.
        drive: String,
    },
    /// Have the box back itself up each day at this time, from now on.
    SetBackupTime {
        /// The hour there, 0 to 23.
        hour: u8,
        /// The minute.
        minute: u8,
        /// Where: a time zone, such as `Europe/London`.
        zone: String,
    },
    /// Whose box the newest backup on a drive is of, and when it was made.
    /// Nothing is changed.
    LookAtBackup {
        /// Which, as [`Request::Backup`] named it.
        drive: String,
        /// The recovery code of the box the backup is of.
        code: Secret,
    },
    /// Bring a box nobody has claimed back from the newest backup on a
    /// drive. One in a cluster takes the place there of the box the backup
    /// is of, which is removed. The box restarts when it is done.
    BringBack {
        /// Which, as [`Request::Backup`] named it.
        drive: String,
        /// The recovery code of the box the backup is of.
        code: Secret,
        /// The accounts other boxes had copied to that one, as they have
        /// them now: in a cluster, the only copies the box gets.
        copies: Vec<Copied>,
    },
    /// Take a version list: which versions this box may be offered. It is
    /// refused unless both release keys signed it and it is no older than
    /// the one the box has.
    AcceptList {
        /// The list, whole.
        list: String,
        /// Its signature file, whole.
        signature: String,
    },
    /// Keep what is new in the version that is offered, which whoever asks
    /// fetched from beside the version list: refused unless both release
    /// keys signed it and it is about that version.
    AcceptWords {
        /// The words' file, whole.
        words: String,
        /// Its signature file, whole.
        signature: String,
    },
    /// Is there a newer version this box may be offered?
    Offer {},
    /// Make this box one of the lab's, which reads a version list of its own
    /// with versions that are still being tried on it, or an ordinary one.
    LabBox {
        /// Whether it is to be one.
        on: bool,
    },
    /// What the clock says, when it was last set, and whether it can be
    /// right. It is not part of the health verdict, which decides whether
    /// an update is kept.
    Clock {},
    /// Set the clock, and the machine's own.
    SetClock {
        /// Seconds since 1970-01-01, UTC.
        seconds: u64,
    },
    /// What the dashboard shows a browser to prove that it is this box. Made
    /// the first time it is asked for.
    Certificates {},
    /// What this box proves who it is to another box with.
    Identity {},
    /// The boxes of this box's cluster: itself alone, or with others.
    Cluster {},
    /// An Owner has read that this box was taken out of its cluster.
    LeftSeen {},
    /// Add a box that an Owner accepted.
    AddMember {
        /// What it goes by until an Owner gives it another name.
        name: String,
        /// Its two keys.
        keys: cluster::Authority,
    },
    /// Give a box in the cluster another name.
    RenameMember {
        /// Which.
        id: String,
        /// The name.
        name: String,
    },
    /// Take a box out of the cluster. The others get a new authority.
    RemoveMember {
        /// Which.
        id: String,
    },
    /// Give a box in the cluster a role in the team, or with none take its
    /// role away. The box that had the role has none after.
    GiveRole {
        /// Which.
        id: String,
        /// The role.
        role: Option<cluster::Role>,
    },
    /// Make the cluster a team: its first four boxes get the four roles.
    MakeTeam {},
    /// This box's role in the team, and what the team was asked.
    Team {},
    /// Ask the team for something. Only on the coordinator's box.
    AskTeam {
        /// What for, in the person's words.
        text: String,
        /// The repository at GitHub, as `owner/name`.
        repository: String,
        /// The branch to work on. Empty: the repository's main one.
        #[serde(default)]
        branch: String,
        /// Whether a person merges, and not the tester.
        #[serde(default)]
        person_merges: bool,
        /// Who asks.
        by: String,
    },
    /// The list of what happened, and what `person` has seen of it (#394).
    Notices {
        /// Who looks.
        person: String,
    },
    /// Somebody pressed "Seen".
    NoticesSeen {
        /// Who.
        person: String,
        /// The highest number on the page they pressed it on.
        upto: u64,
    },
    /// Which boxes of the cluster are not answering at this moment, as the
    /// dashboard hears them.
    SilentBoxes {
        /// Their names; empty when all answer.
        names: Vec<String>,
    },
    /// What people asked for a job to do, and what was answered.
    JobRequests {},
    /// Ask for a job.
    AskForJob {
        /// A short name.
        name: String,
        /// What it should do, in the person's words.
        words: String,
        /// Who asks.
        by: String,
    },
    /// An Owner's yes or no to a request.
    AnswerRequest {
        /// Which, by its number.
        id: u64,
        /// Yes or no.
        yes: bool,
        /// A few words with it.
        words: String,
        /// Who answers.
        by: String,
    },
    /// Take in another member's copy of the list.
    MergeMembers {
        /// The id of the box it came from.
        from: String,
        /// It.
        members: cluster::Members,
    },
    /// When the dashboard last heard other members, and the jobs they said
    /// they have, so that it can still say both after a restart. Of two for
    /// a box the later one is kept: `pipeosd` holds it, and writes it now
    /// and then.
    Seen {
        /// By id, in seconds since 1970. Empty only asks what is kept.
        seen: std::collections::BTreeMap<String, u64>,
        /// By id. Empty only asks what is kept.
        jobs: std::collections::BTreeMap<String, HeardJobs>,
    },
    /// The authority for `pipeos.local`, to hand to another member. It is
    /// refused when that box is not one at this moment.
    SharedAuthority {
        /// The id of the box it is for.
        to: String,
    },
    /// Take another member's authority, if it is later than this box's.
    TakeAuthority {
        /// The id of the box it came from, which has to be a member still.
        from: String,
        /// It.
        authority: SharedAuthority,
    },
    /// Join the cluster that accepted this box. Only for a box that nobody
    /// has claimed and that is in no cluster.
    Join {
        /// The list, with this box in it.
        members: cluster::Members,
        /// The cluster's authority.
        authority: SharedAuthority,
    },
    /// Show the six digits on the box's own screen.
    ShowDigits {
        /// Them.
        digits: u32,
    },
    /// Who may sign in to this box. Nobody: it has not been claimed.
    Accounts {},
    /// Claim a box that nobody has: make its first account, an Owner's.
    FirstOwner {
        /// The person's name.
        name: String,
        /// Their password.
        password: Secret,
    },
    /// Is this that person's password? Whoever asks for a stranger sees to it
    /// that they cannot ask often.
    SignIn {
        /// The name typed.
        name: String,
        /// The password typed.
        password: Secret,
        /// The address it was typed at, when there is one: wrong passwords
        /// are counted for it.
        #[serde(default)]
        from: Option<std::net::IpAddr>,
    },
    /// Give an Owner a new password, for the recovery code.
    Recover {
        /// The code typed.
        code: Secret,
        /// Which Owner.
        name: String,
        /// Their new password.
        password: Secret,
    },
    /// Make a new recovery code, and end the old one.
    NewRecoveryCode {},
    /// What became of the encrypted data volume at this start (#439).
    Volume {},
    /// Open the data volume of a stick that came from another machine, by
    /// its box's recovery code, and restart.
    OpenVolume {
        /// The code typed.
        code: Secret,
    },
    /// An Owner has the recovery code on paper.
    RecoveryCodeKept {},
    /// Add an account.
    AddAccount {
        /// The person's name.
        name: String,
        /// What they may do.
        role: Role,
        /// Their password.
        password: Secret,
    },
    /// Change what someone may do.
    SetRole {
        /// Whose account.
        name: String,
        /// What they may do from now on.
        role: Role,
    },
    /// Give someone a new password.
    SetPassword {
        /// Whose account.
        name: String,
        /// The new password.
        password: Secret,
    },
    /// Take an account away.
    RemoveAccount {
        /// Whose.
        name: String,
    },
    /// An account as another member is to have it, for an Owner who copies
    /// it there.
    CopyOfAccount {
        /// Whose.
        name: String,
        /// The id of the box it is for, which has to be a member.
        to: String,
    },
    /// Write down which boxes an account was copied to from here.
    SetCopies {
        /// Whose.
        name: String,
        /// The ids of the boxes.
        to: Vec<String>,
    },
    /// Take an account that an Owner copied here from another member.
    TakeAccount {
        /// The id of the box it came from, which has to be a member.
        from: String,
        /// It.
        account: AccountCopy,
    },
    /// Take away an account that was copied here.
    DropAccount {
        /// The id of the box that says so, which has to be a member.
        from: String,
        /// Whose.
        name: String,
    },
    /// The script the assistant was asked for, if there is one. Also says
    /// whether the assistant is on.
    Draft {},
    /// Make ready to ask the assistant for a job's script. Nothing is sent
    /// until [`Request::SendDraft`].
    StartDraft {
        /// The job's name.
        name: String,
        /// What it should do.
        task: String,
        /// What should come out.
        wanted: String,
        /// The office's files it reads.
        files: Vec<String>,
        /// The account that asked.
        by: String,
    },
    /// Make ready to ask the assistant to look at a job whose last run
    /// failed. Nothing is sent until [`Request::SendDraft`].
    FixJob {
        /// The job.
        job: String,
        /// The account that asked.
        by: String,
    },
    /// Send it to the assistant, try what comes back, and answer when both
    /// are over.
    SendDraft {
        /// Which, as [`Draft::id`] says.
        id: u64,
    },
    /// Let the assistant reach a site too, and be ready to send it again.
    AllowDraftSite {
        /// Which.
        id: u64,
        /// The site.
        site: String,
        /// The account that allowed it.
        by: String,
    },
    /// Add the script as a job, or make it the script of the job it changes.
    AddDraft {
        /// Which.
        id: u64,
        /// The account that added it.
        by: String,
    },
    /// Do not: it is forgotten.
    DropDraft {},
    /// Run a job now, as its own user, and wait for it: at most
    /// [`JOB_LIMIT`].
    RunJob {
        /// The job.
        job: String,
    },
}

/// A stick that a new one could be made on.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlankStick {
    /// What to call it when asking for it to be written.
    pub id: String,
    /// What it says it is: its maker and model.
    pub what: String,
    /// Its size, in bytes.
    pub size: u64,
    /// It has no partitions. One that is not empty may hold something.
    pub empty: bool,
}

/// How a backup went.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupRun {
    /// When, in seconds since 1970.
    pub at: u64,
    /// Why it failed, if it did.
    pub problem: Option<String>,
    /// When the last one that worked was made, if one ever was.
    #[serde(default)]
    pub good: Option<u64>,
}

/// What `pipeosd` says back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "answer", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Response {
    /// The answer to [`Request::Version`].
    Version {
        /// The version `pipeosd` was built as.
        version: String,
    },
    /// The answer to [`Request::HardwareFacts`]. A fact the hardware does
    /// not give is `None`.
    HardwareFacts {
        /// The model name, such as "ThinkCentre M920q".
        model: Option<String>,
        /// The machine's serial number.
        serial: Option<String>,
        /// The firmware (BIOS) version.
        firmware: Option<String>,
        /// The security chip (TPM): what was found at this start, in words.
        chip: Option<String>,
    },
    /// The answer to [`Request::Health`].
    Health {
        /// Pass, or fail with the check that failed and why.
        verdict: Verdict,
    },
    /// The answer to [`Request::Page`]: what the dashboard answered, with
    /// its first lines as a browser gets them.
    Page {
        /// The status line, the headers, an empty line and the page.
        said: String,
    },
    /// The answer to [`Request::ResidentManages`] and
    /// [`Request::SetResidentManages`].
    ResidentManages {
        /// Whether the resident assistant may manage the box.
        on: bool,
    },
    /// The answer to [`Request::Remote`] and [`Request::SetRemote`].
    Remote {
        /// The public key that may log in over ssh, or `None` if ssh is
        /// off.
        key: Option<String>,
    },
    /// The answer to [`Request::Name`] and [`Request::SetName`]: the name
    /// that is saved now, or `None` if the box has never been named.
    Name {
        /// The box's name.
        name: Option<String>,
    },
    /// The answer to [`Request::Sticks`].
    Sticks {
        /// What there is, perhaps nothing.
        sticks: Vec<BlankStick>,
    },
    /// The answer to [`Request::MakeStick`]: it is finished, and was read
    /// back and checked.
    StickMade {},
    /// The answer to [`Request::Keys`], [`Request::SetKey`],
    /// [`Request::RemoveKey`] and [`Request::TakeKey`].
    Keys {
        /// The names of the keys the box holds.
        held: Vec<String>,
    },
    /// The answer to [`Request::Team`] and [`Request::AskTeam`].
    Team {
        /// This box's role, if it has one.
        role: Option<cluster::Role>,
        /// What the team was asked, the newest first.
        asked: Vec<TeamAsk>,
    },
    /// The answer to [`Request::Notices`], [`Request::NoticesSeen`] and
    /// [`Request::SilentBoxes`].
    Notices {
        /// The newest first.
        notices: Vec<Notice>,
        /// The highest number the person has seen; 0 if none.
        seen: u64,
    },
    /// The answer to [`Request::JobRequests`], [`Request::AskForJob`] and
    /// [`Request::AnswerRequest`].
    JobRequests {
        /// Them, the oldest first.
        requests: Vec<JobRequest>,
    },
    /// The answer to [`Request::Usage`].
    Usage {
        /// Whether the box has the assistant.
        assistant: bool,
        /// The time zone days and months are counted in.
        zone: String,
        /// The calls of today.
        today: Used,
        /// The calls of this month.
        month: Used,
        /// The calls of this month by the job that made them.
        jobs: Vec<JobUsed>,
    },
    /// The answer to [`Request::Fetched`], [`Request::KeepFetched`] and
    /// [`Request::RemoveFetched`].
    Fetched {
        /// The version of the program the box has; none when it is off.
        version: Option<String>,
        /// The folder where a fetched program is left to be taken in.
        incoming: String,
    },
    /// The answer to [`Request::BuildTools`], [`Request::KeepBuildTools`]
    /// and [`Request::RemoveBuildTools`].
    BuildTools {
        /// Whether the box has them.
        on: bool,
        /// The folder where the fetched files are left to be taken in.
        incoming: String,
        /// Where each file is fetched from, as this version's list has it.
        /// The checksums stay with `pipeosd`, which reads them itself.
        from: Vec<String>,
    },
    /// The answer to [`Request::Backup`].
    Backup {
        /// Whether the box has the key a backup is sealed with. One that
        /// got its recovery code before backups were built has not, until
        /// a new code is made.
        ready: bool,
        /// How the last one went, if there was one.
        last: Option<BackupRun>,
        /// The drives one could be made on, perhaps none.
        drives: Vec<BlankStick>,
        /// The time of day an Owner chose; `None` if none did.
        #[serde(default)]
        time: Option<When>,
    },
    /// The answer to [`Request::SetBackupTime`].
    BackupTimeSet {},
    /// The answer to [`Request::BackUp`]: it is on the drive, whole.
    BackedUp {},
    /// The answer to [`Request::Volume`].
    Volume {
        /// How it was found; `None` where nobody looked, as in the installer.
        state: Option<VolumeState>,
        /// Whether the recovery code opens it.
        code: bool,
    },
    /// The answer to [`Request::OpenVolume`]: it opens here from now on, and
    /// the box restarts.
    VolumeOpened {},
    /// The answer to [`Request::LookAtBackup`].
    Backed {
        /// The name of the box the backup is of.
        name: String,
        /// When it was made, in seconds since 1970.
        at: u64,
        /// That box's id in a cluster, empty if the backup does not say.
        id: String,
        /// Whether other boxes were in its cluster.
        others: bool,
        /// The accounts on it, without their passwords.
        people: Vec<Account>,
    },
    /// The answer to [`Request::BringBack`]: the box is as it was, and
    /// restarts.
    BroughtBack {
        /// The name of the box that came back.
        name: String,
        /// The people in the backup who have no account on the box now.
        left_out: Vec<String>,
        /// The Owners who were copied to the box of the backup and are as
        /// the backup has them, as it would have had no Owner otherwise.
        kept: Vec<String>,
    },
    /// The answer to [`Request::AcceptList`], [`Request::Offer`] and
    /// [`Request::LabBox`].
    Offer {
        /// Whether this is one of the lab's boxes, by the lab's list.
        lab: bool,
        /// The version that is running.
        running: String,
        /// The newest version the box may be offered, if one is newer.
        newer: Option<String>,
        /// How long that version's image is, in bytes.
        size: Option<u64>,
        /// The directory a fetched image is left in for [`Request::Install`].
        incoming: String,
        /// The day the list was signed, such as 2027-03-02.
        signed: Option<String>,
        /// Why nothing can be said about newer versions: there is no list,
        /// or it is out of date.
        problem: Option<String>,
        /// What is new in `newer`, one line each, if the box has its words.
        changes: Vec<String>,
    },
    /// The answer to [`Request::Clock`] and [`Request::SetClock`]. Times are
    /// seconds since 1970-01-01, UTC.
    Clock {
        /// What the clock says now.
        now: u64,
        /// When it was last set; `None` if it never was on this box.
        last_set: Option<u64>,
        /// Why it cannot be right, if it cannot.
        wrong: Option<String>,
    },
    /// The answer to [`Request::Update`] and [`Request::Install`]: the image is in the slot, the
    /// slot will be tried at the next start, and the box is restarting.
    Written {
        /// The slot that now holds it, `a` or `b`.
        slot: String,
        /// The version in it.
        version: String,
    },
    /// The answer to [`Request::GoBackPlan`].
    GoBackPlan {
        /// The slot the earlier version is in, `a` or `b`.
        slot: String,
        /// The version in it.
        version: String,
        /// The parts of the saved state that would be as they were before
        /// the update: changes made to them since would be lost.
        lost: Vec<String>,
    },
    /// The answer to [`Request::GoBack`]: the other slot will be tried at
    /// the next start, and the box is restarting.
    GoingBack {
        /// The slot, `a` or `b`.
        slot: String,
        /// The version in it.
        version: String,
    },
    /// The answer to [`Request::Versions`].
    Versions {
        /// The version that is running.
        running: String,
        /// The slot it is running from, `a` or `b`; `None` on a machine
        /// that was not started as a box.
        slot: Option<String>,
        /// The slot the box starts from.
        good: Option<String>,
        /// The version waiting to be tried at the next start, if any.
        waiting: Option<String>,
        /// What became of each version that was tried, oldest first.
        tried: Vec<Tried>,
    },
    /// The answer to [`Request::Certificates`]: one for `pipeos.local`, and
    /// one for the box's own name if it has been given one.
    Certificates {
        /// Them, `pipeos.local` first.
        certificates: Vec<Certificate>,
    },
    /// The answer to [`Request::Identity`]: a seed for each key, as
    /// hexadecimal text.
    Identity {
        /// For Ed25519.
        ed25519: Secret,
        /// For ML-DSA-87.
        ml_dsa_87: Secret,
    },
    /// The answer to [`Request::Cluster`], and to each request that changes
    /// it: how it is now.
    Cluster {
        /// This box's id.
        id: String,
        /// The list.
        members: cluster::Members,
        /// Which authority it has: two boxes that say the same have the same.
        authority: String,
        /// Whether this box was taken out of a cluster, and no Owner has
        /// said that they read so.
        left: bool,
    },
    /// The answer to [`Request::SharedAuthority`].
    SharedAuthority {
        /// It.
        authority: SharedAuthority,
    },
    /// The answer to [`Request::ShowDigits`].
    Shown {},
    /// The answer to [`Request::Accounts`], and to each request that changes
    /// them: how they are now.
    Accounts {
        /// Who may sign in.
        accounts: Vec<Account>,
        /// Each time the recovery code was used, in seconds since 1970.
        recovered: Vec<u64>,
        /// Whether an Owner said that they have the recovery code on paper.
        code_kept: bool,
    },
    /// The answer to [`Request::FirstOwner`] and
    /// [`Request::NewRecoveryCode`]. It is not kept, and not said again.
    RecoveryCode {
        /// The code.
        code: Secret,
    },
    /// The answer to [`Request::Seen`].
    Seen {
        /// What is kept now, for the boxes that are members.
        seen: std::collections::BTreeMap<String, u64>,
        /// The jobs kept now, for the same.
        jobs: std::collections::BTreeMap<String, HeardJobs>,
    },
    /// The answer to [`Request::Given`].
    Given {
        /// The names of the accounts.
        accounts: Vec<String>,
        /// The names of the keys.
        keys: Vec<String>,
    },
    /// The answer to [`Request::TakenOut`], [`Request::NoteTakenOut`] and
    /// [`Request::TakenOutDone`].
    TakenOut {
        /// Them, the one taken out first first.
        boxes: Vec<TakenOut>,
    },
    /// The answer to [`Request::CopyOfAccount`].
    AccountCopy {
        /// It.
        account: AccountCopy,
    },
    /// The answer to [`Request::SignIn`], when the password was right.
    SignedIn {
        /// Whose it was.
        account: Account,
    },
    /// The answer to [`Request::WriteOut`]: all of it is on the stick.
    WrittenOut {},
    /// The answer to [`Request::Jobs`].
    Jobs {
        /// Them, by name.
        jobs: Vec<Job>,
        /// The folder with what they left: `held` and `published`, each with
        /// a folder for each job, with one for each run. The dashboard reads
        /// it itself, because a file can be larger than an answer.
        results: String,
    },
    /// The answer to [`Request::Script`].
    Script {
        /// It.
        script: String,
        /// The end of what its last run printed, or the one going on.
        #[serde(default)]
        printed: String,
    },
    /// The answer to each request that changes a job, or what it left.
    JobSaved {
        /// The job.
        job: String,
    },
    /// The answer to [`Request::RunJob`]: it ran, well or not.
    JobRan {
        /// The number it ended with; `None` if something stopped it.
        code: Option<i32>,
        /// The end of what it printed.
        output: String,
    },
    /// The answer to [`Request::Draft`] and to each request about one.
    Draft {
        /// Whether the assistant is on. When it is not, there is no draft.
        assistant: bool,
        /// It.
        draft: Option<Box<Draft>>,
    },
    /// The request was not carried out.
    Refused {
        /// Why, in words a person can read.
        reason: String,
    },
}

/// What became of a version that was tried.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Tried {
    /// The version.
    pub version: String,
    /// Whether the box stayed on it.
    pub kept: bool,
    /// If it did not: why, in words a person can read.
    pub reason: Option<String>,
}

/// The health verdict. There is no third answer: a check that could not be
/// made, or did not finish in time, is a fail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Verdict {
    /// Every check passed.
    Pass {},
    /// The first check on the list that did not pass.
    Fail {
        /// Which check, in the words the list uses.
        check: String,
        /// Why, in words a person can read.
        reason: String,
    },
}

/// What can go wrong when asking.
#[derive(Debug)]
pub enum DoorError {
    /// The socket could not be reached, or the connection broke.
    Io(io::Error),
    /// A line was longer than [`MAX_FRAME`].
    TooLong,
    /// The other side closed the connection without a full line.
    Closed,
    /// The line was not a request or an answer this build knows.
    Malformed(String),
}

impl std::fmt::Display for DoorError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DoorError::Io(e) => write!(f, "{e}"),
            DoorError::TooLong => write!(f, "the message is longer than {MAX_FRAME} bytes"),
            DoorError::Closed => write!(f, "the connection closed before a full message arrived"),
            DoorError::Malformed(why) => write!(f, "not a message this version knows: {why}"),
        }
    }
}

impl std::error::Error for DoorError {}

impl From<io::Error> for DoorError {
    fn from(e: io::Error) -> Self {
        DoorError::Io(e)
    }
}

/// Reads one line of at most [`MAX_FRAME`] bytes, without its newline.
///
/// Never holds more than `MAX_FRAME` bytes, however much the other side
/// sends.
pub fn read_frame(stream: impl Read) -> Result<Vec<u8>, DoorError> {
    let mut line = Vec::new();
    let mut limited = BufReader::new(stream.take(MAX_FRAME as u64));
    limited.read_until(b'\n', &mut line)?;
    match line.pop() {
        Some(b'\n') => Ok(line),
        Some(_) if line.len() + 1 >= MAX_FRAME => Err(DoorError::TooLong),
        _ => Err(DoorError::Closed),
    }
}

/// Writes one message as a line of JSON.
pub fn write_frame(mut stream: impl Write, message: &impl Serialize) -> Result<(), DoorError> {
    let mut line = serde_json::to_vec(message).map_err(|e| DoorError::Malformed(e.to_string()))?;
    line.push(b'\n');
    if line.len() > MAX_FRAME {
        return Err(DoorError::TooLong);
    }
    stream.write_all(&line)?;
    stream.flush()?;
    Ok(())
}

// How what a person typed about a job is read. The dashboard and the
// command line both read it with these, so that they accept the same jobs.

/// The longest script, in bytes: as JSON it must fit in a request.
pub const LONGEST_SCRIPT: usize = 32 * 1024;

/// A job's name as it was meant: a capital letter, or a space before or
/// after it, is not what makes it another job.
pub fn job_name(typed: &str) -> String {
    typed.trim().to_lowercase()
}

/// A time of day as `16:00` or `9:05`, with or without spaces around it.
/// Whether there is such a time is `pipeosd`'s to say.
pub fn job_time(typed: &str) -> Option<(u8, u8)> {
    let (hour, minute) = typed.trim().split_once(':')?;
    let digits = |text: &str| text.bytes().all(|byte| byte.is_ascii_digit());
    if !(1..=2).contains(&hour.len()) || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    Some((hour.parse().ok()?, minute.parse().ok()?))
}

/// Whether a job can be given this script. Its length is counted with the
/// line ends it is kept with: a browser sends longer ones.
pub fn check_script(script: &str) -> Result<(), String> {
    if script.len() - script.matches("\r\n").count() > LONGEST_SCRIPT {
        return Err(format!("a script is at most {} KB", LONGEST_SCRIPT / 1024));
    }
    if !script.starts_with("#!") {
        return Err("a script's first line says what runs it, such as #!/bin/sh".into());
    }
    Ok(())
}

/// Turns one line into a request, or says why it is not one.
pub fn parse_request(line: &[u8]) -> Result<Request, DoorError> {
    serde_json::from_slice(line).map_err(|e| DoorError::Malformed(e.to_string()))
}

/// Asks `pipeosd`, listening at `socket`, to carry out `request`.
pub fn ask(socket: &Path, request: &Request) -> Result<Response, DoorError> {
    ask_within(socket, request, TIMEOUT)
}

/// As [`ask`], waiting up to `wait` for the answer: for a request whose
/// answer takes time by design.
pub fn ask_within(socket: &Path, request: &Request, wait: Duration) -> Result<Response, DoorError> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(wait))?;
    stream.set_write_timeout(Some(TIMEOUT))?;
    // `pipeosd` may refuse and close before it has read the request: then
    // the write can fail, and the refusal is still there to be read. The
    // answer is what the caller came for, so a failed write is reported only
    // when no answer arrived.
    let sent = write_frame(&stream, request);
    let line = match (read_frame(&stream), sent) {
        (Ok(line), _) => line,
        (Err(_), Err(not_sent)) => return Err(not_sent),
        (Err(no_answer), Ok(())) => return Err(no_answer),
    };
    serde_json::from_slice(&line).map_err(|e| DoorError::Malformed(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_typed_about_a_job_is_read_one_way() {
        assert_eq!(job_name("  Weekly-Report "), "weekly-report");
        assert_eq!(job_time(" 16:00 "), Some((16, 0)));
        assert_eq!(job_time("9:05"), Some((9, 5)));
        for bad in [
            "", "16", "9:5", "16:005", "16:00pm", "16:00:00", "+9:00", "009:00", "16 : 00",
        ] {
            assert_eq!(job_time(bad), None, "{bad}");
        }
        let longest = format!("#!{}", "\n".repeat(LONGEST_SCRIPT - 2));
        assert!(check_script(&longest.replace('\n', "\r\n")).is_ok());
        assert!(check_script(&format!("{longest}x")).is_err());
        assert!(check_script("").is_err());
    }

    #[test]
    fn a_decision_is_written_as_the_lines_in_the_file_are() {
        let line = r#"{"by":"Sam","did":"not trusted","job":"report","run":null,"when":86400}"#;
        let decision: Decision = serde_json::from_str(line).unwrap();
        assert_eq!((decision.did, decision.run), (Decided::NotTrusted, None));
        assert_eq!(serde_json::to_string(&decision).unwrap(), line);
    }

    #[test]
    fn a_request_is_one_short_line() {
        let mut out = Vec::new();
        write_frame(&mut out, &Request::HardwareFacts {}).unwrap();
        assert_eq!(out, b"{\"request\":\"hardware-facts\"}\n");
    }

    #[test]
    fn every_request_survives_the_trip() {
        let named = Request::SetName { name: "desk".into() };
        for request in [
            Request::Version {},
            Request::HardwareFacts {},
            Request::Health {},
            Request::Name {},
            Request::Remote {},
            Request::SetRemote { key: None },
            Request::Page {
                path: "/cluster".into(),
                form: None,
            },
            Request::ResidentManages {},
            Request::SetResidentManages { on: true },
            Request::Versions {},
            Request::GoBackPlan {},
            Request::GoBack {},
            Request::Update { file: "/x".into() },
            Request::Install {},
            named,
            Request::SetJob {
                job: "x".into(),
                script: "#!/bin/sh\n".into(),
                new: true,
            },
            Request::SetEgress {
                job: "x".into(),
                hosts: vec!["api.example".into()],
                max_bytes: Some(1024),
                by: "Sam".into(),
            },
            Request::SetToFiles {
                job: "x".into(),
                to_files: true,
                by: "Sam".into(),
            },
            Request::SetJobLan {
                job: "x".into(),
                allow_lan: true,
                by: "Sam".into(),
            },
            Request::SetJobTls12 {
                job: "x".into(),
                allow_tls12: true,
                by: "Sam".into(),
            },
            Request::RunJob { job: "x".into() },
            Request::Draft {},
            Request::StartDraft {
                name: "x".into(),
                task: "x".into(),
                wanted: "x".into(),
                files: vec!["a.csv".into()],
                by: "Sam".into(),
            },
            Request::FixJob {
                job: "x".into(),
                by: "Sam".into(),
            },
            Request::SendDraft { id: 1 },
            Request::AllowDraftSite {
                id: 1,
                site: "api.example".into(),
                by: "Sam".into(),
            },
            Request::AddDraft {
                id: 1,
                by: "Sam".into(),
            },
            Request::DropDraft {},
            Request::WriteOut {},
            Request::Clock {},
            Request::Offer {},
            Request::LabBox { on: true },
            Request::Sticks {},
            Request::MakeStick { stick: "sdb-9".into() },
            Request::Keys {},
            Request::SetKey {
                name: "GH_TOKEN".into(),
                value: Secret::new("x".into()),
            },
            Request::RemoveKey {
                name: "GH_TOKEN".into(),
            },
            Request::TakeKey {
                from: "x".into(),
                name: "GH_TOKEN".into(),
                value: Some(Secret::new("x".into())),
            },
            Request::SetKept {
                job: "x".into(),
                kept: true,
                keys: vec!["GH_TOKEN".into()],
                by: "Sam".into(),
            },
            Request::GiveRole {
                id: "x".into(),
                role: Some(cluster::Role::Tester),
            },
            Request::MakeTeam {},
            Request::Team {},
            Request::AskTeam {
                text: "x".into(),
                repository: "x/y".into(),
                branch: "next".into(),
                person_merges: true,
                by: "Sam".into(),
            },
            Request::JobRequests {},
            Request::AskForJob {
                name: "x".into(),
                words: "x".into(),
                by: "Sam".into(),
            },
            Request::AnswerRequest {
                id: 1,
                yes: true,
                words: "x".into(),
                by: "Sam".into(),
            },
            Request::Fetched {
                program: Program::Claude,
            },
            Request::KeepFetched {
                program: Program::Pipe,
                version: "1.2.3".into(),
                checksum: "00".into(),
            },
            Request::RemoveFetched { program: Program::Pipe },
            Request::Usage {},
            Request::BuildTools {},
            Request::KeepBuildTools {},
            Request::RemoveBuildTools {},
            Request::Backup {},
            Request::BackUp { drive: "sdb-9".into() },
            Request::SetBackupTime {
                hour: 2,
                minute: 30,
                zone: "Europe/London".into(),
            },
            Request::LookAtBackup {
                drive: "sdb-9".into(),
                code: Secret::new("x".into()),
            },
            Request::LeftSeen {},
            Request::BringBack {
                drive: "sdb-9".into(),
                code: Secret::new("x".into()),
                copies: Vec::new(),
            },
            Request::AcceptList {
                list: "{}".into(),
                signature: "{}".into(),
            },
            Request::AcceptWords {
                words: "{}".into(),
                signature: "{}".into(),
            },
            Request::SetClock { seconds: 1 },
        ] {
            let mut out = Vec::new();
            write_frame(&mut out, &request).unwrap();
            let line = read_frame(out.as_slice()).unwrap();
            assert_eq!(parse_request(&line).unwrap(), request);
        }
    }

    #[test]
    fn a_verdict_is_pass_or_fail_and_nothing_else() {
        let fail = Response::Health {
            verdict: Verdict::Fail {
                check: "the door".into(),
                reason: "shut".into(),
            },
        };
        let mut out = Vec::new();
        write_frame(&mut out, &fail).unwrap();
        assert_eq!(
            out,
            b"{\"answer\":\"health\",\"verdict\":{\"is\":\"fail\",\"check\":\"the door\",\"reason\":\"shut\"}}\n"
        );
        let pass: Response = serde_json::from_str(r#"{"answer":"health","verdict":{"is":"pass"}}"#).unwrap();
        assert_eq!(
            pass,
            Response::Health {
                verdict: Verdict::Pass {}
            }
        );
        assert!(serde_json::from_str::<Response>(r#"{"answer":"health","verdict":{"is":"unknown"}}"#).is_err());
        assert!(serde_json::from_str::<Response>(r#"{"answer":"health","verdict":{"is":"pass","but":"x"}}"#).is_err());
    }

    #[test]
    fn only_a_request_on_the_list_with_its_own_fields_is_a_request() {
        for not_one in [
            &br#"{"request":"run","command":"id"}"#[..],
            br#"{"request":"version","as":"root"}"#,
        ] {
            assert!(matches!(parse_request(not_one), Err(DoorError::Malformed(_))));
        }
    }

    #[test]
    fn a_line_is_read_up_to_the_limit_and_refused_unparsed_over_it() {
        let mut exact = vec![b'a'; MAX_FRAME - 1];
        exact.push(b'\n');
        assert_eq!(read_frame(exact.as_slice()).unwrap().len(), MAX_FRAME - 1);
        let long = vec![b'a'; MAX_FRAME * 2];
        assert!(matches!(read_frame(long.as_slice()), Err(DoorError::TooLong)));
    }

    #[test]
    fn a_line_cut_short_is_not_accepted() {
        assert!(matches!(
            read_frame(&b"{\"request\":\"version\"}"[..]),
            Err(DoorError::Closed)
        ));
        assert!(matches!(read_frame(&b""[..]), Err(DoorError::Closed)));
    }

    #[test]
    fn a_refusal_sent_before_the_request_was_read_is_still_heard() {
        use std::os::unix::net::UnixListener;

        let dir = std::env::temp_dir().join(format!("door-refusal-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let socket = dir.join("door.sock");
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        const TIMES: usize = 200;
        // answers without reading, then closes: what pipeosd does to a
        // caller it will not serve
        let server = std::thread::spawn(move || {
            for stream in listener.incoming().take(TIMES) {
                let refusal = Response::Refused { reason: "no".into() };
                write_frame(&stream.unwrap(), &refusal).unwrap();
            }
        });
        // many times, because which side gets there first is a race, and
        // the answer must be heard either way
        for _ in 0..TIMES {
            let answer = ask(&socket, &Request::Version {});
            assert!(matches!(answer, Ok(Response::Refused { .. })), "{answer:?}");
        }
        server.join().unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
