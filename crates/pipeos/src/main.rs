//! `pipeos`, the unprivileged program and the command people type.
//!
//! It has no privilege of its own. What needs root it asks of `pipeosd`,
//! through the door. What each command does is in `commands`.

mod announce;
mod asks;
mod fetched;
mod install;
mod look;
mod measure;
mod pipe_key;
mod update;
mod usage;
mod wanted;
mod work;

use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "usage: pipeos [--socket PATH] COMMAND

  version     the version of this program and of pipeosd
  hardware    what this box's hardware says it is
  health      is this box healthy: pass, or fail and why; and what is
              known about its clock
  update FILE update to the system image in FILE, which must have its
              signature file, FILE.sig, beside it: check it, write it to
              the slot this box is not running from, read it back, check
              it again, and restart to try it once
  upgrade [FROM]
              fetch the newest version the version list offers, from its
              release or from the address FROM, and update to it
  go-back     say which version this box ran before, and what going back
              to it would lose; nothing is changed
  go-back --yes
              restart into that version, in the other slot, and stay on
              it if it is healthy
  versions    the version running, the slot this box starts from, and
              what became of the versions that were tried
  name        this box's name
  name NEW    give this box a name
  set-job NAME FILE
              give the job NAME the script in FILE; a job that is there
              gets it in place of the one it had
  new-job NAME FILE
              the same for a new job: refused if there is a job NAME
  jobs        every job, when it runs next, and how it last went
  schedule NAME DAYS TIME ZONE
              have the job NAME run by itself, such as: schedule report
              mon,fri 16:00 Europe/London
  schedule NAME never
              no longer
  remove-job NAME
              erase the job NAME, its files and what waits for approval
  usage       what the assistant has cost: today, this month and by job
  role        what this box does in a team
  role NAME   give it a role: coordinator, builder, tester, runner, tester-and-runner, or none
  assistant   whether the assistant is on, and which Claude Code it has
  assistant on [FROM]
              fetch Claude Code from Anthropic, or from the address FROM,
              and keep it if it is what Anthropic published
  assistant off
              remove it from this box
  board       whether the board is on, and which pipe it has
  board on [FROM]
              fetch pipe from its own site, or from the address FROM, and
              keep it if it is what pipe published
  board off
              remove it from this box
  tools       whether the build tools are on: a C compiler, make and Rust
  tools on [FROM]
              fetch the files this version's list names, from where it
              says or from the address FROM, and keep them if each is the
              file the list names
  tools off
              remove them from this box
  asked       what jobs asked to reach when they last ran and were refused,
              a line each, such as: report wants to reach api.example.com
  allow NAME SITE
              let the job NAME reach SITE from its next run, as the
              button Allow does on the box's first page
  egress NAME SITES
              the sites the job NAME may reach, with commas between, such
              as: egress report api.example.com,files.example.com. With
              `none` it reaches nothing, which is how a job begins
  egress-lan NAME allow|block
              let the job NAME reach sites on the local network, or not
  egress-tls12 NAME allow|block
              let the job NAME reach sites that speak only TLS 1.2, or not
  remote      whether this box can be managed from another computer over
              ssh, and with which key
  remote on KEYFILE
              turn that on for the one public key in KEYFILE; whoever has
              its other half logs in as the user manage, who is not root
  remote off  turn it off
  log         the last of what the dashboard wrote about itself
  show PATH   what a page of this box says, as words: show /cluster. For
              whoever looks after the box over ssh, who is taken for an
              Owner; `pipeos pages` lists the paths
  press PATH [FIELD=VALUE ...]
              press a button of a page, with what would be typed into
              its form: press /team/ask 'text=A page that shows the
              time' repository=office/site. FIELD=- reads the value from
              what is piped in, so that a key is in no command line:
              press /secrets/keep name=GH_TOKEN everywhere=on value=-.
              A cluster key from pipe.online gives every box of the
              cluster its own name there: press /secrets/pipe value=-.
              Accounts, passwords and claiming a box stay in the browser
  sticks      the USB sticks a new pipeOS stick could be made on
  make-stick STICK
              say what would be erased to make STICK, one of those, a
              pipeOS stick with the version that is running
  make-stick STICK --yes
              make it: everything on it is erased
  installer   make sticks, asking at the keyboard which (the installer's
              own stick starts this)
  updates     is there a newer version this box may be offered
  updates LIST
              take the version list in the file LIST, which must have its
              signature file, LIST.sig, beside it
  lab-box on|off
              read the lab's version list, with versions on it that are
              still being tried, or the ordinary one again
  look [LIST] fetch the version list, or the one at the address LIST, and
              say whether there is a newer version
  look --daily
              do that once a day until it is stopped; the box runs this
              by itself
  clock       what the clock says, when it was last set, and whether it
              can be right
  set-clock SECONDS
              set the clock: SECONDS since 1970, as `date +%s` prints
  dashboard [SECURE PLAIN [PIPE]]
              serve the pages a browser opens, until it is stopped: at the
              address SECURE (0.0.0.0:443), and at PLAIN (0.0.0.0:80) only
              where to find them. It also answers for the box's names on
              the local network, and keeps this box in its cluster. The
              box runs this by itself
  measure     measure how well this box's cluster shares out work: the
              record gaps between the primes below a hundred billion, on
              this box alone and then on every box. The dashboard does
              it. One line is printed, to hold beside another cluster's
  measure short
              try that out with a tenth of the numbers
  pages       every path of the dashboard, and who may ask for it
  write-out   write what is kept in memory (logs, usage, the history of
              jobs) to the box's disk now, and not within the hour
  run-job NAME
              run a job now, as its own user, and print what it printed

  --socket PATH   where pipeosd listens (default /run/pipeos/door.sock)";

/// In this program `println!` and `eprintln!` are these: they write the
/// line and do not mind if nobody is reading. The standard ones stop the
/// program with a crash when the reader has gone, as in `pipeos version |
/// head -n 1`.
macro_rules! println {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stdout(), $($arg)*);
    }};
}
macro_rules! eprintln {
    ($($arg:tt)*) => {{
        use std::io::Write as _;
        let _ = writeln!(std::io::stderr(), $($arg)*);
    }};
}

// after the two above, which they use
mod boxes;
mod commands;
mod web;

fn main() -> ExitCode {
    let mut socket = PathBuf::from(door::DEFAULT_SOCKET);
    let mut command: Option<String> = None;
    let mut given = Vec::new();
    let mut yes = false;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--socket" => match args.next() {
                Some(path) => socket = path.into(),
                None => return usage("--socket needs a value"),
            },
            "-h" | "--help" => {
                println!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--daily" if command.as_deref() == Some("look") => yes = true,
            "--yes" if matches!(command.as_deref(), Some("go-back" | "make-stick")) => yes = true,
            other => match &command {
                None => command = Some(arg),
                Some(command) if given.len() < commands::takes(command) => given.push(arg),
                Some(_) => return usage(&format!("unexpected argument '{other}'")),
            },
        }
    }
    let Some(command) = command else {
        return usage("no command given");
    };
    commands::run(&command, &socket, given, yes).unwrap_or_else(|why| usage(&why))
}

fn usage(why: &str) -> ExitCode {
    eprintln!("pipeos: {why}\n{USAGE}");
    ExitCode::from(2)
}
