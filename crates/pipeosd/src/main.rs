//! `pipeosd`, the privileged program.
//!
//! It listens on a local socket and carries out requests from the fixed list
//! in the `door` crate, for one user only. It does nothing else, and nothing
//! by itself.

mod caller;
mod hardware;
mod health;
mod state;

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use door::{DoorError, Request, Response};

/// How many connections are served at once. One more is told to try again.
const MAX_CONNECTIONS: usize = 16;

#[derive(Debug)]
struct Settings {
    socket: PathBuf,
    allow_uid: u32,
    sys_root: PathBuf,
    health_limit: Duration,
    state_dir: PathBuf,
    data_volume: PathBuf,
    mounts: PathBuf,
}

const USAGE: &str = "usage: pipeosd --allow-uid UID [--socket PATH] [--sys-root DIR] [--health-limit SECONDS]
               [--data-volume DIR] [--state-dir DIR] [--mounts FILE]
       pipeosd --version

  --allow-uid UID   the one user whose requests are carried out (required)
  --socket PATH     where to listen (default /run/pipeos/door.sock)
  --sys-root DIR    read hardware facts from DIR instead of /sys
  --health-limit SECONDS
                    how long the health verdict may take (default 30)
  --data-volume DIR where the data volume is mounted (default /data)
  --state-dir DIR   where the saved state is kept (default state, in the
                    data volume)
  --mounts FILE     read what is mounted from FILE instead of /proc/mounts";

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Option<Settings>, String> {
    let mut socket = PathBuf::from(door::DEFAULT_SOCKET);
    let mut sys_root = PathBuf::from("/sys");
    let mut allow_uid = None;
    let mut health_limit = door::HEALTH_LIMIT;
    let mut state_dir = None;
    let mut data_volume = PathBuf::from("/data");
    let mut mounts = PathBuf::from("/proc/mounts");
    while let Some(arg) = args.next() {
        let mut value = |name: &str| args.next().ok_or(format!("{name} needs a value"));
        match arg.as_str() {
            "--version" => return Ok(None),
            "--socket" => socket = value("--socket")?.into(),
            "--sys-root" => sys_root = value("--sys-root")?.into(),
            "--state-dir" => state_dir = Some(PathBuf::from(value("--state-dir")?)),
            "--data-volume" => data_volume = value("--data-volume")?.into(),
            "--mounts" => mounts = value("--mounts")?.into(),
            "--allow-uid" => {
                let text = value("--allow-uid")?;
                allow_uid = Some(
                    text.parse::<u32>()
                        .map_err(|_| format!("--allow-uid: '{text}' is not a user number"))?,
                );
            }
            "--health-limit" => {
                let text = value("--health-limit")?;
                health_limit = match text.parse::<u64>() {
                    Ok(seconds) if seconds > 0 => Duration::from_secs(seconds),
                    _ => {
                        return Err(format!(
                            "--health-limit: '{text}' is not a number of seconds, 1 or more"
                        ));
                    }
                };
            }
            other => return Err(format!("unknown argument '{other}'")),
        }
    }
    let allow_uid = allow_uid.ok_or("--allow-uid is required: pipeosd serves one user and has no default")?;
    Ok(Some(Settings {
        socket,
        allow_uid,
        sys_root,
        health_limit,
        state_dir: state_dir.unwrap_or_else(|| data_volume.join("state")),
        data_volume,
        mounts,
    }))
}

fn main() -> ExitCode {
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
    meet_saved_state(&settings);
    let listener = listen(&settings.socket)?;
    eprintln!(
        "pipeosd: listening on {} for user {}",
        settings.socket.display(),
        settings.allow_uid
    );
    let settings = Arc::new(settings);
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
/// decided by [`caller::uid`] on each connection, from what the kernel says,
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
fn answer(stream: &UnixStream, settings: &Settings) {
    let _ = stream.set_read_timeout(Some(door::TIMEOUT));
    let _ = stream.set_write_timeout(Some(door::TIMEOUT));
    match caller::uid(stream) {
        Ok(uid) if uid == settings.allow_uid => {}
        Ok(uid) => {
            eprintln!("pipeosd: refused user {uid}");
            return refuse(stream, "this user may not ask pipeosd for anything");
        }
        Err(e) => {
            eprintln!("pipeosd: could not tell who is asking: {e}");
            return refuse(stream, "could not tell who is asking");
        }
    }
    let response = match door::read_frame(stream).and_then(|line| door::parse_request(&line)) {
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

/// The whole of what `pipeosd` can do. One arm per request on the list.
fn carry_out(request: &Request, settings: &Settings) -> Response {
    match request {
        Request::Version {} => Response::Version {
            version: release::Version::built_as_text(),
        },
        Request::HardwareFacts {} => hardware::facts(&settings.sys_root),
        Request::Name {} => name(settings),
        Request::SetName { name: new } => {
            if !state::is_a_box_name(new) {
                return Response::Refused {
                    reason: "a name is 1 to 63 of a to z, 0 to 9 and -, and does not begin or end with -".into(),
                };
            }
            match state::State::at(&settings.state_dir).write(&state::NAME, new.as_str().into()) {
                Ok(()) => name(settings),
                Err(e) => Response::Refused { reason: e.to_string() },
            }
        }
        Request::Health {} => Response::Health {
            verdict: health::verdict(health::checks(&places(settings)), settings.health_limit),
        },
    }
}

/// Where the checks look.
fn places(settings: &Settings) -> health::Places {
    health::Places {
        socket: settings.socket.clone(),
        data_volume: settings.data_volume.clone(),
        mounts: settings.mounts.clone(),
        state_dir: settings.state_dir.clone(),
    }
}

/// Lets this version meet the saved state, once, before anything is asked:
/// a newer version copies it and upgrades it, an older one going back takes
/// from the copy what it cannot read. A build that is not a release has no
/// version to compare and leaves the state alone; so does a box whose data
/// volume is not mounted, which the health verdict reports.
fn meet_saved_state(settings: &Settings) {
    let Some(running) = release::Version::built_as() else {
        return;
    };
    if let Err(why) = health::data_volume_is_mounted(&places(settings)) {
        eprintln!("pipeosd: the saved state was not looked at: {why}");
        return;
    }
    match state::State::at(&settings.state_dir).arrive(running, state::PARTS) {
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
    use super::*;

    fn args(list: &[&str]) -> Result<Option<Settings>, String> {
        parse_args(list.iter().map(|s| s.to_string()))
    }

    #[test]
    fn there_is_no_default_user() {
        assert!(args(&[]).unwrap_err().contains("--allow-uid is required"));
        assert!(args(&["--socket", "/tmp/x"]).is_err());
    }

    #[test]
    fn the_user_must_be_a_number() {
        assert!(args(&["--allow-uid", "root"]).is_err());
        assert!(args(&["--allow-uid", "-1"]).is_err());
        assert_eq!(args(&["--allow-uid", "1000"]).unwrap().unwrap().allow_uid, 1000);
    }

    #[test]
    fn the_health_limit_is_whole_seconds_and_never_none() {
        assert_eq!(
            args(&["--allow-uid", "1"]).unwrap().unwrap().health_limit,
            door::HEALTH_LIMIT
        );
        let two = args(&["--allow-uid", "1", "--health-limit", "2"]).unwrap().unwrap();
        assert_eq!(two.health_limit, Duration::from_secs(2));
        assert!(args(&["--allow-uid", "1", "--health-limit", "0"]).is_err());
        assert!(args(&["--allow-uid", "1", "--health-limit", "soon"]).is_err());
    }

    #[test]
    fn an_unknown_argument_stops_it() {
        assert!(args(&["--allow-uid", "1", "--allow-all"]).is_err());
    }
}
