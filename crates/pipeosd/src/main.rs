//! `pipeosd`, the privileged program.
//!
//! It listens on a local socket and carries out requests from the fixed list
//! in the `door` crate, for one user only. It does nothing else, and nothing
//! by itself.

mod accounts;
mod backup;
mod boot;
mod caller;
mod certificates;
mod chip;
mod clock;
mod drafts;
mod egress;
mod fetched;
mod given;
mod hardware;
mod health;
mod installer;
mod job_requests;
mod jobs;
mod membership;
mod notices;
mod offers;
mod remote;
mod requests;
mod resident;
mod results;
mod screen;
mod slots;
mod state;
mod team;
mod tools;
mod updating;
mod usage;
mod volume;
mod watchdog;
mod when;
mod working;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread;
use std::time::Duration;

use door::{DoorError, Request, Response};
use requests::carry_out;

/// How many connections are served at once. One more is told to try again.
const MAX_CONNECTIONS: usize = 16;

#[derive(Debug)]
struct Settings {
    socket: PathBuf,
    allow_uid: u32,
    /// The user who logs in over ssh, if the image has one (`remote.rs`).
    manage_uid: Option<u32>,
    sys_root: PathBuf,
    health_limit: Duration,
    state_dir: PathBuf,
    data_volume: PathBuf,
    mounts: PathBuf,
    dev_root: PathBuf,
    command_line: PathBuf,
    boot_dir: Option<PathBuf>,
    release_keys: PathBuf,
    /// The list of build tools (`tools.rs`).
    build_tools: PathBuf,
    working: working::Working,
    /// What happened, kept for whoever was not looking (#394).
    notices: notices::Notices,
    write_out_every: Duration,
    back_up_every: Duration,
    watchdog: Option<PathBuf>,
    egress_test: egress::TestOptions,
}

const USAGE: &str = "usage: pipeosd --allow-uid UID [--socket PATH] [--sys-root DIR] [--health-limit SECONDS]
               [--data-volume DIR] [--state-dir DIR] [--mounts FILE]
               [--dev-root DIR] [--command-line FILE] [--boot-dir DIR]
               [--release-keys DIR] [--build-tools FILE] [--working-dir DIR]
               [--write-out-every SECONDS]
               [--watchdog FILE]
       pipeosd --version

  --allow-uid UID   the one user whose requests are carried out (required)
  --socket PATH     where to listen (default /run/pipeos/door.sock)
  --sys-root DIR    read hardware facts from DIR instead of /sys
  --health-limit SECONDS
                    how long the health verdict may take (default 30)
  --data-volume DIR where the data volume is mounted (default /data)
  --state-dir DIR   where the saved state is kept (default state, in the
                    data volume)
  --mounts FILE     read what is mounted from FILE instead of /proc/mounts
  --dev-root DIR    find devices in DIR instead of /dev
  --command-line FILE
                    read the kernel command line from FILE instead of
                    /proc/cmdline
  --boot-dir DIR    the stick's first partition is mounted at DIR; without
                    this pipeosd mounts it itself for as long as it needs
  --release-keys DIR
                    the two public keys a release must be signed by are in
                    DIR instead of /etc/pipeos/release-keys
  --build-tools FILE
                    the list of build tools is FILE instead of
                    /usr/share/pipeos/build-tools.lock
  --working-dir DIR the memory the working set is kept in (default working,
                    beside the socket)
  --write-out-every SECONDS
                    how often the working set is written to the data volume
                    (default 3600)
  --back-up-every SECONDS
                    how long after a backup the box makes the next by itself
                    (default 86400)
  --watchdog FILE   hold off the machine's watchdog, FILE, while this program
                    answers. Once it has, the machine restarts when this
                    program ends";

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Settings>, String> {
    let mut socket = PathBuf::from(door::DEFAULT_SOCKET);
    let mut sys_root = PathBuf::from("/sys");
    let mut allow_uid = None;
    let mut manage_uid = None;
    let mut health_limit = door::HEALTH_LIMIT;
    let mut state_dir = None;
    let mut data_volume = PathBuf::from("/data");
    let mut mounts = PathBuf::from("/proc/mounts");
    let mut dev_root = PathBuf::from("/dev");
    let mut command_line = PathBuf::from("/proc/cmdline");
    let mut boot_dir = None;
    let mut working_dir = None;
    let mut write_out_every = Duration::from_secs(3600);
    let mut back_up_every = Duration::from_secs(24 * 3600);
    let mut watchdog = None;
    let mut egress_test = egress::TestOptions::default();
    let mut release_keys = PathBuf::from(release::signature::Keys::IN_THE_IMAGE);
    let mut build_tools = PathBuf::from(tools::LIST_IN_THE_IMAGE);
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--version" => return Ok(None),
            "--socket" => socket = value("--socket")?.into(),
            "--sys-root" => sys_root = value("--sys-root")?.into(),
            "--state-dir" => state_dir = Some(PathBuf::from(value("--state-dir")?)),
            "--data-volume" => data_volume = value("--data-volume")?.into(),
            "--mounts" => mounts = value("--mounts")?.into(),
            "--dev-root" => dev_root = value("--dev-root")?.into(),
            "--command-line" => command_line = value("--command-line")?.into(),
            "--boot-dir" => boot_dir = Some(PathBuf::from(value("--boot-dir")?)),
            "--working-dir" => working_dir = Some(PathBuf::from(value("--working-dir")?)),
            "--watchdog" => watchdog = Some(PathBuf::from(value("--watchdog")?)),
            "--egress-test-loopback" => egress_test.allow_loopback = true,
            "--egress-test-roots" => egress_test.roots = Some(value("--egress-test-roots")?.into()),
            "--egress-test-host" => {
                let spec = value("--egress-test-host")?;
                let (host, ip) = spec
                    .split_once('=')
                    .ok_or_else(|| format!("--egress-test-host: '{spec}' needs HOST=IP"))?;
                let ip = ip
                    .parse()
                    .map_err(|_| format!("--egress-test-host: '{ip}' is not an IP address"))?;
                egress_test.host_overrides.insert(host.to_ascii_lowercase(), ip);
            }
            "--release-keys" => release_keys = value("--release-keys")?.into(),
            "--build-tools" => build_tools = value("--build-tools")?.into(),
            "--allow-uid" => {
                let text = value("--allow-uid")?;
                allow_uid = Some(
                    text.parse::<u32>()
                        .map_err(|_| format!("--allow-uid: '{text}' is not a user number"))?,
                );
            }
            "--manage-uid" => {
                let text = value("--manage-uid")?;
                manage_uid = Some(
                    text.parse::<u32>()
                        .map_err(|_| format!("--manage-uid: '{text}' is not a user number"))?,
                );
            }
            "--health-limit" => {
                health_limit = seconds("--health-limit", &value("--health-limit")?)?;
            }
            "--write-out-every" => {
                write_out_every = seconds("--write-out-every", &value("--write-out-every")?)?;
            }
            "--back-up-every" => {
                back_up_every = seconds("--back-up-every", &value("--back-up-every")?)?;
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let allow_uid = allow_uid.ok_or("--allow-uid is required: pipeosd serves one user and has no default")?;
    let memory = working_dir.unwrap_or_else(|| socket.with_file_name("working"));
    Ok(Some(Settings {
        working: working::Working::new(&memory, &data_volume.join("working")),
        notices: notices::Notices::default(),
        write_out_every,
        back_up_every,
        watchdog,
        egress_test,
        socket,
        allow_uid,
        manage_uid,
        sys_root,
        health_limit,
        state_dir: state_dir.unwrap_or_else(|| data_volume.join("state")),
        data_volume,
        mounts,
        dev_root,
        command_line,
        boot_dir,
        release_keys,
        build_tools,
    }))
}

fn seconds(name: &str, text: &str) -> Result<Duration, String> {
    match text.parse::<u64>() {
        Ok(seconds) if seconds > 0 => Ok(Duration::from_secs(seconds)),
        _ => Err(format!("{name}: '{text}' is not a number of seconds, 1 or more")),
    }
}

/// `pipeosd open-volume DEVICE DISK`, run by `pipeos-data` before anything
/// else: prints what to mount, or `memory` when nothing there may be used.
fn open_volume(device: &str, disk: &str) -> ExitCode {
    let run_dir = Path::new("/run/pipeos");
    let chip = chip::Chip::at(Path::new("/dev"), run_dir);
    match volume::meet(Path::new(device), Path::new(disk), &chip, run_dir) {
        Ok(mount) => {
            println!("{}", mount.unwrap_or_else(|| "memory".into()).display());
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("pipeosd: data volume: {why}");
            ExitCode::FAILURE
        }
    }
}

fn main() -> ExitCode {
    let given: Vec<String> = std::env::args().skip(1).collect();
    if let [verb, device, disk] = &given[..]
        && verb == "open-volume"
    {
        return open_volume(device, disk);
    }
    let settings = match parse_args(std::env::args().skip(1)) {
        Ok(Some(settings)) => settings,
        Ok(None) => {
            println!("pipeosd {}", release::Version::built_as_text());
            return ExitCode::SUCCESS;
        }
        Err(why) => {
            eprintln!("pipeosd: {why}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match serve(settings) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("pipeosd: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Makes the socket and answers until killed.
fn serve(settings: Settings) -> io::Result<()> {
    let start = updating::meet_slots(&settings);
    // from the wrong slot the saved state is not touched: this may be an
    // older version than the one that last wrote it
    if !matches!(start, Some(boot::Start::WrongSlot | boot::Start::WrongSlotAgain)) {
        meet_saved_state(&settings, after_rejected_update(start.as_ref()));
    }
    if let Err(why) = close_directories(&settings) {
        eprintln!("pipeosd: {why}");
    }
    // a key that whoever made the stick left on it, for a box that is to
    // be looked after with no browser
    if !matches!(start, Some(boot::Start::WrongSlot | boot::Start::WrongSlotAgain))
        && let Some(key) = updating::text_on_stick(&settings, remote::ON_THE_STICK)
    {
        remote::take_from_stick(&settings.state_dir, &key);
    }
    if let Err(why) = health::data_volume_is_mounted(&places(&settings)).and_then(|()| settings.working.fill()) {
        eprintln!("pipeosd: working set: {why}");
    }
    let listener = listen(&settings.socket)?;
    eprintln!(
        "pipeosd: listening on {} for user {}",
        settings.socket.display(),
        settings.allow_uid
    );
    jobs::stop_leftovers();
    match egress::hold_ports() {
        0 => {}
        missing => eprintln!("pipeosd: {missing} of the ports for jobs' sites are taken by another program"),
    }
    {
        // it takes a second or two, and nothing waits for it
        let chip = the_chip(&settings);
        let data = settings.data_volume.clone();
        thread::spawn(move || chip::look(&chip, &data));
    }
    if let Some(state) = volume::state(run_dir(&settings)).filter(|state| state.is_shut()) {
        thread::spawn(move || screen::keep_saying_shut(state));
    }
    if let Some(watchdog) = &settings.watchdog {
        watchdog::hold_off(watchdog.clone(), settings.socket.clone());
    }
    let settings = Arc::new(settings);
    if let Some(boot::Start::Trial(trying)) = start {
        // the door is open now, which the verdict's first check needs
        let settings = Arc::clone(&settings);
        thread::spawn(move || {
            updating::decide_trial(&settings, &trying);
            run_jobs_on_time(&settings);
        });
    } else {
        let settings = Arc::clone(&settings);
        thread::spawn(move || run_jobs_on_time(&settings));
    }
    {
        let settings = Arc::clone(&settings);
        thread::spawn(move || {
            loop {
                thread::sleep(settings.write_out_every);
                // saves when a time server last set it
                clock::look(&settings.state_dir);
                if let Err(why) = write_out(&settings) {
                    eprintln!("pipeosd: working set: {why}");
                }
            }
        });
    }
    {
        let settings = Arc::clone(&settings);
        thread::spawn(move || {
            loop {
                thread::sleep(settings.back_up_every.min(Duration::from_secs(60)));
                back_up_when_due(&settings);
            }
        });
    }
    {
        let settings = Arc::clone(&settings);
        thread::spawn(move || notices::watch(&settings));
    }
    let busy = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let stream = match stream {
            Ok(stream) => stream,
            Err(e) => {
                eprintln!("pipeosd: a connection failed before it began: {e}");
                continue;
            }
        };
        if busy.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            busy.fetch_sub(1, Ordering::SeqCst);
            refuse(&stream, "too many requests at once; try again");
            continue;
        }
        let (settings, busy) = (Arc::clone(&settings), Arc::clone(&busy));
        thread::spawn(move || {
            answer(&stream, &settings);
            busy.fetch_sub(1, Ordering::SeqCst);
        });
    }
    Ok(())
}

/// Binds the socket. A socket file left behind by an earlier run is
/// replaced; one that another `pipeosd` is answering on is not.
///
/// The socket file is open to every local user on purpose: who may ask is
/// decided by [`caller::who`] on each connection, from what the kernel says,
/// and not by the file's permissions.
fn listen(socket: &Path) -> io::Result<UnixListener> {
    let at = |e: io::Error, what: &str| io::Error::new(e.kind(), format!("cannot {what} {}: {e}", socket.display()));
    if UnixStream::connect(socket).is_ok() {
        return Err(io::Error::new(
            io::ErrorKind::AddrInUse,
            format!("another pipeosd is already answering on {}", socket.display()),
        ));
    }
    match fs::remove_file(socket) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(at(e, "replace")),
    }
    let listener = UnixListener::bind(socket).map_err(|e| at(e, "listen on"))?;
    fs::set_permissions(socket, fs::Permissions::from_mode(0o666)).map_err(|e| at(e, "open up"))?;
    Ok(listener)
}

/// Handles one connection: checks who is asking, reads one request, answers.
/// What the user who logs in over ssh is refused (`remote.rs`): the box's
/// own keys and its authority, everything about accounts, passwords and the
/// recovery code, and what boxes of a cluster say to each other. What is
/// left is what the command line asks, each of which a button does too.
fn only_the_pages_ask(request: &Request) -> bool {
    matches!(
        request,
        Request::Identity {}
            | Request::Certificates {}
            | Request::SharedAuthority { .. }
            | Request::TakeAuthority { .. }
            | Request::MergeMembers { .. }
            | Request::Seen { .. }
            | Request::Join { .. }
            | Request::TakeKey { .. }
            | Request::Given { .. }
            | Request::SilentBoxes { .. }
            | Request::NoteTakenOut { .. }
            | Request::TakenOut {}
            | Request::TakenOutDone { .. }
            | Request::Accounts {}
            | Request::FirstOwner { .. }
            | Request::SignIn { .. }
            | Request::Recover { .. }
            | Request::NewRecoveryCode {}
            | Request::OpenVolume { .. }
            | Request::RecoveryCodeKept {}
            | Request::AddAccount { .. }
            | Request::SetRole { .. }
            | Request::SetPassword { .. }
            | Request::RemoveAccount { .. }
            | Request::CopyOfAccount { .. }
            | Request::SetCopies { .. }
            | Request::TakeAccount { .. }
            | Request::DropAccount { .. }
            | Request::ShowDigits { .. }
            | Request::SetResidentManages { .. }
    )
}

fn answer(stream: &UnixStream, settings: &Settings) {
    let _ = stream.set_read_timeout(Some(door::TIMEOUT));
    let _ = stream.set_write_timeout(Some(door::TIMEOUT));
    let mut managing = false;
    match caller::who(stream) {
        Ok((uid, _)) if uid == settings.allow_uid => {}
        Ok((uid, _)) if settings.manage_uid == Some(uid) => managing = true,
        // the box's resident assistant, where an Owner let it
        Ok((uid, _)) if resident::is_managing(&settings.data_volume, &settings.state_dir, uid) => managing = true,
        // pipeosd asking itself, for the health verdict's first check
        Ok((_, pid)) if pid == std::process::id() => {}
        Ok((uid, _)) => {
            eprintln!("pipeosd: refused user {uid}");
            return refuse(stream, "this user may not ask pipeosd for anything");
        }
        Err(e) => {
            eprintln!("pipeosd: could not tell who is asking: {e}");
            return refuse(stream, "could not tell who is asking");
        }
    }
    let response = match door::read_frame(stream).and_then(|line| door::parse_request(&line)) {
        Ok(request) if managing && only_the_pages_ask(&request) => Response::Refused {
            reason: "that is asked by the box's own pages only, not over ssh".into(),
        },
        // the pages take whoever asks this for an Owner: the dashboard, which
        // may ask everything else, is not who this is for
        Ok(Request::Page { .. }) if !managing => Response::Refused {
            reason: "that is for whoever manages this box: over ssh, or its resident assistant if an Owner let it"
                .into(),
        },
        Ok(request) => carry_out(&request, settings),
        Err(DoorError::Malformed(_)) => Response::Refused {
            reason: "not a request on the list".into(),
        },
        Err(DoorError::TooLong) => Response::Refused {
            reason: "the request is too long".into(),
        },
        // nothing arrived, or the caller went away: there is nobody to answer
        Err(DoorError::Closed | DoorError::Io(_)) => return,
    };
    let _ = door::write_frame(stream, &response);
}

fn refuse(stream: &UnixStream, reason: &str) {
    let _ = door::write_frame(stream, &Response::Refused { reason: reason.into() });
}

/// The directory `pipeosd` keeps its own short-lived things in.
fn run_dir(settings: &Settings) -> &Path {
    settings.socket.parent().unwrap_or(Path::new("/run/pipeos"))
}

fn the_chip(settings: &Settings) -> chip::Chip {
    chip::Chip::at(&settings.dev_root, run_dir(settings))
}

/// Does `keep`, which makes a recovery code this box's, once that code opens
/// the encrypted data volume; where there is none, just does it.
fn with_code_for_volume<T>(
    settings: &Settings,
    code: &str,
    keep: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    match volume::Volume::running(the_chip(settings), run_dir(settings)) {
        Some(volume) => volume.change_code(code, keep),
        None => keep(),
    }
}

fn make_stick(id: &str, settings: &Settings) -> Result<(), String> {
    installer::Installer {
        own: updating::own_stick(settings)?,
        mounts: &settings.mounts,
        keys: release::signature::Keys::read(&settings.release_keys)
            .map_err(|e| format!("this version's release keys cannot be read: {e}"))?,
        boot_partition: Path::new(installer::BOOT_PARTITION),
    }
    .make(id)
}

/// The key backups are sealed with comes from the recovery code, and can
/// only be worked out while the code is here (#243). Without it the box
/// works, and says that it cannot be backed up.
pub(crate) fn keep_backup_key(settings: &Settings, code: &door::Secret) {
    if let Err(why) = backup::keep_key(&settings.data_volume, code.text(), None) {
        eprintln!("pipeosd: {why}");
    }
}

/// What a backup holds of this box.
const BACKED_UP: [&str; 5] = [
    state::NAME.name,
    state::ACCOUNTS.name,
    state::CERTIFICATES.name,
    state::CLUSTER.name,
    state::BACKUP_TIME.name,
];

/// Opens a drive that [`installer::sticks`] offers now.
fn backup_drive(id: &str, settings: &Settings) -> Result<std::fs::File, String> {
    let own = updating::own_stick(settings)?;
    if !installer::sticks(&own, &settings.mounts)?
        .iter()
        .any(|stick| stick.id == id)
    {
        return Err(format!("{id} is not a drive that can be used: look at the list again"));
    }
    let name = id.rsplit_once('-').map_or(id, |(name, _)| name);
    std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(settings.dev_root.join(name))
        .map_err(|e| format!("the drive {id} cannot be opened: {e}"))
}

pub(crate) fn back_up(drive: &str, settings: &Settings) -> Result<(), String> {
    // what is kept in memory goes to the stick first, and so into the backup
    write_out(settings)?;
    let mut drive = backup_drive(drive, settings)?;
    let name = match name(settings) {
        Response::Name { name: Some(name) } => name,
        _ => String::new(),
    };
    let places = backup::Places {
        state: &settings.state_dir,
        parts: &BACKED_UP,
        data: &settings.data_volume,
    };
    let head = backup::make(&mut drive, places, &name, clock::now())?;
    eprintln!("pipeosd: backed up to a drive, as {} at {}", head.name, head.at);
    Ok(())
}

/// The box backs itself up (#243): a day after the last backup, or each day
/// at the time an Owner chose, to the drive that holds its backups, which it
/// knows by its own mark on it. It begins once an Owner has made the first by
/// hand, which is what chooses the drive. A backup that is due with no such
/// drive plugged in has failed, and one that failed is tried again every hour.
pub(crate) fn back_up_when_due(settings: &Settings) {
    let Some(last) = backup::last(&settings.data_volume) else {
        return;
    };
    let chosen = backup::chosen(&state::State::at(&settings.state_dir));
    let now = clock::now();
    if !backup::is_due(&last, chosen.as_ref(), settings.back_up_every, now) {
        return;
    }
    let drives = updating::own_stick(settings).and_then(|own| installer::sticks(&own, &settings.mounts));
    let ours = drives.unwrap_or_default().into_iter().find(|drive| {
        backup_drive(&drive.id, settings)
            .is_ok_and(|mut drive| backup::is_of_this_box(&mut drive, &settings.data_volume))
    });
    let done = match ours {
        Some(drive) => back_up(&drive.id, settings),
        None => Err("the drive with this box's backups is not plugged in".into()),
    };
    if let Err(why) = &done {
        eprintln!("pipeosd: the day's backup: {why}");
    }
    backup::note(&settings.data_volume, now, &done);
    notices::look(settings);
}

/// The box a backup on a drive is of, for the Owner to see before it is
/// brought back.
pub(crate) fn look_at_backup(drive: &str, code: &str, settings: &Settings) -> Result<Response, String> {
    let mut drive = backup_drive(drive, settings)?;
    let (head, parts) = backup::look(&mut drive, &accounts::as_made(code)?)?;
    let was = parts
        .get(state::CLUSTER.name)
        .map(|part| membership::of_backup(part))
        .transpose()?;
    let (id, name, others) = was.unwrap_or_default();
    let people = parts
        .get(state::ACCOUNTS.name)
        .map(|part| accounts::in_backup(part))
        .transpose()?
        .unwrap_or_default();
    Ok(Response::Backed {
        people,
        name: if head.name.is_empty() { name } else { head.name },
        at: head.at,
        id,
        others,
    })
}

/// Only onto a box that nobody has claimed: it takes on the people, jobs
/// and files of the box the backup is of. It never takes that box's keys for
/// speaking to others. One that is in a cluster already has taken the dead
/// box's place in it when this returns (#433).
pub(crate) fn bring_back(
    drive: &str,
    code: &str,
    copies: &[door::Copied],
    settings: &Settings,
) -> Result<Response, String> {
    health::data_volume_is_mounted(&places(settings))?;
    let _one = membership::one_at_a_time();
    let state = || state::State::at(&settings.state_dir);
    let (people, _, _) = accounts::Accounts::of(state()).list()?;
    if !people.is_empty() {
        return Err("a backup is brought back onto a new box only, and this one is in use".into());
    }
    let cluster = membership::Cluster::of(state());
    let in_one = cluster.has_others()?;
    let mut drive = backup_drive(drive, settings)?;
    // typed off paper: as the box wrote it when it made the key
    let code = accounts::as_made(code)?;
    let (_, parts) = backup::look(&mut drive, &code)?;
    let was = parts
        .get(state::CLUSTER.name)
        .map(|part| membership::of_backup(part))
        .transpose()?;
    let in_backup = parts
        .get(state::ACCOUNTS.name)
        .map(|part| accounts::in_backup(part))
        .transpose()?
        .unwrap_or_default();
    // in a cluster, the certificates are the cluster's and stay
    // the time of the backup is the office's choice, and comes with it
    let restored: &[&str] = if in_one {
        &[state::ACCOUNTS.name, state::BACKUP_TIME.name]
    } else {
        &[
            state::NAME.name,
            state::ACCOUNTS.name,
            state::CERTIFICATES.name,
            state::BACKUP_TIME.name,
        ]
    };
    let places = backup::Places {
        state: &settings.state_dir,
        parts: restored,
        data: &settings.data_volume,
    };
    let head = backup::bring_back(&mut drive, places, &code)?;
    jobs::all_from_now(&settings.data_volume)?;
    // the copies in the backup may be old, and their home boxes do not know
    // that they are here
    let people = accounts::Accounts::of(state());
    let mut kept = Vec::new();
    if in_one {
        let dead = was.as_ref().map(|was| was.0.as_str());
        let mut now = Vec::new();
        for copy in copies {
            if Some(copy.from.as_str()) != dead && cluster.has_other(&copy.from)? {
                now.push(copy.clone());
            }
        }
        kept = people.replace_copied(now, |id| Some(id) != dead && cluster.has_other(id).unwrap_or(false))?;
    } else if was.as_ref().is_some_and(|was| was.2) {
        // by itself, as a box that was taken out is
        people.forget_copied()?;
        // whoever was copied and is here still is an Owner that stayed
        let (now, _, _) = people.list()?;
        kept = in_backup
            .iter()
            .filter(|one| one.from.is_some() && now.iter().any(|is| is.name == one.name))
            .map(|one| one.name.clone())
            .collect();
    }
    let (now, _, _) = people.list()?;
    let left_out = in_backup
        .into_iter()
        .filter(|one| !now.iter().any(|is| is.name.to_lowercase() == one.name.to_lowercase()))
        .map(|one| one.name)
        .collect();
    if let Some((dead, listed, _)) = was {
        let name = if head.name.is_empty() { &listed } else { &head.name };
        if in_one {
            cluster.take_place_of(&dead, name)?;
        } else if state::check_name(name).is_ok() {
            cluster.name_this_box(name)?;
        }
    }
    // one from before codes were long is not let near the volume: the first
    // page asks for a new one
    if accounts::is_strong(&code) {
        with_code_for_volume(settings, &code, || Ok(()))?;
    }
    eprintln!(
        "pipeosd: brought back the box {} from its backup of {}",
        head.name, head.at
    );
    close_directories(settings)?;
    // it goes on backing itself up, counted from the backup it came from
    backup::note(&settings.data_volume, head.at, &Ok(()));
    Ok(Response::BroughtBack {
        name: head.name,
        left_out,
        kept,
    })
}

fn the_offer(settings: &Settings) -> Response {
    let offer = offers::look(&settings.state_dir, release::Version::built_as());
    // so that the place for a fetched image is there; a data volume that is
    // not mounted is the health check's to say
    let _ = close_directories(settings);
    Response::Offer {
        lab: offers::is_lab(&settings.state_dir),
        running: release::Version::built_as_text(),
        newer: offer.newer.map(|version| version.to_string()),
        size: offer.image.map(|(size, _)| size),
        incoming: updating::incoming(&settings.data_volume).display().to_string(),
        signed: offer.signed.map(|day| day.to_string()),
        problem: offer.problem,
        changes: offer.changes,
    }
}

fn the_clock(settings: &Settings) -> Response {
    let clock::Clock { now, last_set, wrong } = clock::look(&settings.state_dir);
    Response::Clock { now, last_set, wrong }
}

/// Runs each job when its time comes, for as long as the box is on. Not by
/// a clock that cannot be right.
pub(crate) fn run_jobs_on_time(settings: &Arc<Settings>) {
    /// How long a job that could not be started is left alone.
    const AGAIN: Duration = Duration::from_secs(10 * 60);
    let mut said = String::new();
    let failed: Arc<std::sync::Mutex<std::collections::BTreeMap<String, std::time::Instant>>> = Arc::default();
    let mut role_said = String::new();
    loop {
        thread::sleep(Duration::from_secs(5));
        // the box's role in a team may have been given on another box
        let settled = health::data_volume_is_mounted(&places(settings))
            .and_then(|()| close_directories(settings))
            .and_then(|()| {
                let _one = membership::one_at_a_time();
                membership::Cluster::of(state::State::at(&settings.state_dir)).role_of_this_box()
            })
            .and_then(|role| {
                let box_name = match name(settings) {
                    Response::Name { name } => name,
                    _ => None,
                };
                // before a job's role changes, so that each call is its role's
                if let Err(why) = usage::take_in(&settings.data_volume, &settings.working) {
                    eprintln!("pipeosd: {why}");
                }
                // each is settled, whatever became of the other
                let team = team::settle(&settings.data_volume, role, box_name.as_deref(), &settings.working);
                resident::settle(&settings.data_volume, box_name.as_deref(), &settings.working).and(team)
            });
        match settled {
            Ok(()) => role_said.clear(),
            Err(why) if why != role_said => {
                eprintln!("pipeosd: the team's job: {why}");
                role_said = why;
            }
            Err(_) => {}
        }
        let due = health::data_volume_is_mounted(&places(settings)).and_then(|()| {
            // not while a backup is being brought back
            let _one = membership::one_at_a_time();
            let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
            let (due, ahead) = jobs::due(&settings.data_volume, now.map_or(0, |now| now.as_secs()))?;
            if due.is_empty() && ahead.is_empty() {
                return Ok(due);
            }
            if let Some(why) = clock::look(&settings.state_dir).wrong {
                return Err(format!("jobs wait, because the clock is wrong: {why}"));
            }
            // the clock was ahead once: from now on they run by this one
            for job in ahead {
                jobs::begin_now(&settings.data_volume, &job)?;
            }
            let mut failed = failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            failed.retain(|_, at| at.elapsed() < AGAIN);
            Ok(due.into_iter().filter(|job| !failed.contains_key(job)).collect())
        });
        match due {
            Ok(due) => {
                said.clear();
                for job in due {
                    let (settings, failed) = (Arc::clone(settings), Arc::clone(&failed));
                    let run = move || match carry_out(&Request::RunJob { job: job.clone() }, &settings) {
                        Response::JobRan { code: Some(0), .. } => {}
                        Response::JobRan { .. } => eprintln!("pipeosd: the job {job} ran and did not work"),
                        Response::Refused { reason } => {
                            // it may not have started at all, and would be due again at once
                            eprintln!("pipeosd: the job {job}: {reason}");
                            let mut failed = failed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
                            failed.insert(job, std::time::Instant::now());
                        }
                        _ => {}
                    };
                    if let Err(e) = thread::Builder::new().spawn(run) {
                        eprintln!("pipeosd: a job was not started: {e}");
                    }
                }
            }
            Err(why) if why != said => {
                eprintln!("pipeosd: {why}");
                said = why;
            }
            Err(_) => {}
        }
    }
}

/// Writes the working set to the stick, if the data volume is mounted.
fn write_out(settings: &Settings) -> Result<(), String> {
    health::data_volume_is_mounted(&places(settings))?;
    if let Err(why) = usage::take_in(&settings.data_volume, &settings.working) {
        eprintln!("pipeosd: {why}");
    }
    settings.working.write_out()
}

/// Closes the data volume's directories, if it is mounted.
fn close_directories(settings: &Settings) -> Result<(), String> {
    health::data_volume_is_mounted(&places(settings))?;
    jobs::close_directories(&settings.data_volume, &settings.state_dir, settings.allow_uid)
}

/// Where the checks look.
fn places(settings: &Settings) -> health::Places {
    health::Places {
        socket: settings.socket.clone(),
        data_volume: settings.data_volume.clone(),
        mounts: settings.mounts.clone(),
        state_dir: settings.state_dir.clone(),
        wrong_slot: WRONG_SLOT.get().cloned(),
        volume: volume::state(run_dir(settings)),
    }
}

/// Set once, at the start, if the box is on a slot it should not be on and
/// a repair of GRUB's file did not change that.
static WRONG_SLOT: OnceLock<String> = OnceLock::new();

/// Restarts the box.
fn restart(why: &str) {
    eprintln!("pipeosd: restarting: {why}");
    if let Err(e) = std::process::Command::new("reboot").status() {
        eprintln!("pipeosd: the box could not be restarted: {e}");
    }
}

/// Whether a saved state that a newer version wrote was written by one that
/// was tried and rejected, and not by one the Owner went back from
/// (`docs/boot-and-update.md` section 7). That is the start after an update
/// that did not last; and an ordinary start too, because if the power went
/// while the saved state was being put back, the next start is an ordinary
/// one with the newer version's state still there. A version gone back to
/// on purpose is being tried at its first start, which is neither.
fn after_rejected_update(start: Option<&boot::Start>) -> bool {
    match start {
        Some(boot::Start::DidNotLast(trying)) => trying.purpose == boot::Purpose::Update,
        Some(boot::Start::Ordinary) => true,
        _ => false,
    }
}

/// Lets this version meet the saved state, once, before anything is asked:
/// a newer version copies it and upgrades it, an older one going back takes
/// from the copy what it cannot read, and an older one that is back because
/// the newer was rejected puts the whole copy back. A build that is not a
/// release has no version to compare and leaves the state alone; so does a
/// box whose data volume is not mounted, which the health verdict reports.
fn meet_saved_state(settings: &Settings, after_rejected: bool) {
    let Some(running) = release::Version::built_as() else {
        return;
    };
    if let Err(why) = health::data_volume_is_mounted(&places(settings)) {
        eprintln!("pipeosd: the saved state was not looked at: {why}");
        return;
    }
    let state = state::State::at(&settings.state_dir);
    let arrival = if after_rejected {
        state.arrive_after_rejected(running, state::PARTS)
    } else {
        state.arrive(running, state::PARTS)
    };
    match arrival {
        Ok(arrival) => {
            if let Some(copy) = &arrival.copied_to {
                eprintln!(
                    "pipeosd: saved state: copied to {} before {running} changed it",
                    copy.display()
                );
            }
            for part in &arrival.upgraded {
                eprintln!("pipeosd: saved state: the {part} was upgraded");
            }
            for part in &arrival.taken_from_copy {
                eprintln!(
                    "pipeosd: saved state: the {part} was taken from the copy; changes since the update are lost"
                );
            }
            for part in &arrival.put_back {
                eprintln!(
                    "pipeosd: saved state: the {part} was put back as it was before the update; changes made while the new version was tried are lost"
                );
            }
            for part in &arrival.unreadable {
                eprintln!("pipeosd: saved state: the {part} cannot be read by {running} and there is no copy");
            }
        }
        Err(e) => eprintln!("pipeosd: {e}"),
    }
}

/// The box's name as it is saved now.
fn name(settings: &Settings) -> Response {
    match state::State::at(&settings.state_dir).read(&state::NAME) {
        Ok(None) => Response::Name { name: None },
        Ok(Some(serde_json::Value::String(name))) => Response::Name { name: Some(name) },
        Ok(Some(_)) => Response::Refused {
            reason: state::StateError::Damaged(state::NAME.name).to_string(),
        },
        Err(e) => Response::Refused { reason: e.to_string() },
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn over_ssh_the_boxs_keys_and_its_accounts_are_refused_and_what_a_button_does_is_not() {
        for refused in [
            Request::Identity {},
            Request::Certificates {},
            Request::Accounts {},
            Request::NewRecoveryCode {},
        ] {
            assert!(super::only_the_pages_ask(&refused), "{refused:?}");
        }
        for done in [
            Request::Health {},
            Request::Install {},
            Request::MakeTeam {},
            Request::Remote {},
        ] {
            assert!(!super::only_the_pages_ask(&done), "{done:?}");
        }
    }

    use super::*;

    fn args(list: &[&str]) -> Result<Option<Settings>, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn only_a_start_after_an_update_that_did_not_last_puts_the_saved_state_back() {
        let trying = |purpose| boot::Trying {
            slot: "b".into(),
            version: "2027.04".into(),
            purpose,
            handed_over: true,
        };
        let update = trying(boot::Purpose::Update);
        let go_back = trying(boot::Purpose::GoBack);
        assert!(after_rejected_update(Some(&boot::Start::DidNotLast(update.clone()))));
        // the power went while it was being put back
        assert!(after_rejected_update(Some(&boot::Start::Ordinary)));
        for on_purpose in [
            None,
            Some(boot::Start::Trial(go_back.clone())),
            Some(boot::Start::Trial(update)),
            Some(boot::Start::DidNotLast(go_back)),
            Some(boot::Start::NoCopy),
        ] {
            assert!(!after_rejected_update(on_purpose.as_ref()), "{on_purpose:?}");
        }
    }

    #[test]
    fn the_arguments_name_one_user_and_a_whole_number_of_seconds() {
        let served = args(&["--allow-uid", "1000"]).unwrap().unwrap();
        assert_eq!((served.allow_uid, served.health_limit), (1000, door::HEALTH_LIMIT));
        let two = args(&["--allow-uid", "1", "--health-limit", "2"]).unwrap().unwrap();
        assert_eq!(two.health_limit, Duration::from_secs(2));
        // no default user, no user by name, no limit of nothing, nothing unknown
        for refused in [
            &[][..],
            &["--socket", "/tmp/x"],
            &["--allow-uid", "root"],
            &["--allow-uid", "1", "--health-limit", "0"],
            &["--allow-uid", "1", "--allow-all"],
        ] {
            assert!(args(refused).is_err(), "{refused:?}");
        }
    }
}
