//! Jobs: what one is, when it runs, what it used, and what was decided about its results.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::{EgressPolicy, EgressSummary};

/// How long a job may run. Then it is stopped.
pub const JOB_LIMIT: Duration = Duration::from_secs(10 * 60);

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

/// A script the assistant is asked to write for a job (#387): what was
/// asked, and what came of it. It is not a job until an
/// Owner adds it. A box has one at a time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    /// What the box knows this one by.
    pub id: u64,
    /// The job's name.
    pub name: String,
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
