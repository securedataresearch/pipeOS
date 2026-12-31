//! The box itself: what it is, whether it is well, its name and its clock.

use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;

use door::{Request, Response, Verdict};

use super::{Done, ask, ask_within, unexpected};

pub fn version(socket: &Path) -> Done {
    println!("pipeos {}", release::Version::built_as_text());
    // not reached is an answer here, not a failure
    match door::ask(socket, &Request::Version {}) {
        Ok(Response::Version { version }) => println!("pipeosd {version}"),
        Ok(other) => return Err(unexpected(other)),
        Err(e) => println!("pipeosd not reached: {e}"),
    }
    Ok(ExitCode::SUCCESS)
}

pub fn hardware(socket: &Path) -> Done {
    match ask(socket, &Request::HardwareFacts {})? {
        Response::HardwareFacts {
            model,
            serial,
            firmware,
            chip,
        } => {
            let show = |fact: Option<String>| fact.unwrap_or_else(|| "not given".into());
            println!("model     {}", show(model));
            println!("serial    {}", show(serial));
            println!("firmware  {}", show(firmware));
            println!("chip      {}", chip.unwrap_or_else(|| "still being looked at".into()));
            if let Response::Volume { state: Some(state), .. } =
                ask_within(socket, &Request::Volume {}, door::PASSWORD_LIMIT)?
            {
                let words = match state {
                    door::VolumeState::Encrypted => "encrypted",
                    door::VolumeState::Plain => "not encrypted: the box's disk is from before that",
                    door::VolumeState::Locked => "locked: it needs the recovery code",
                    door::VolumeState::NoChip => "not made: the security chip is off or missing",
                };
                println!("data      {words}");
            }
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unexpected(other)),
    }
}

/// Anything but a pass fails: a verdict that did not arrive is not one.
pub fn health(socket: &Path) -> Done {
    match ask_within(socket, &Request::Health {}, door::HEALTH_LIMIT + door::TIMEOUT)? {
        Response::Health {
            verdict: Verdict::Pass {},
        } => {
            println!("pass");
            if let Ok(clock @ Response::Clock { .. }) = door::ask(socket, &Request::Clock {}) {
                let _ = show_clock(clock);
            }
            if let Ok(Response::Offer { problem: Some(why), .. }) = door::ask(socket, &Request::Offer {}) {
                println!("updates   not known: {why}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Response::Health {
            verdict: Verdict::Fail { check, reason },
        } => {
            println!("fail: {check}: {reason}");
            Ok(ExitCode::FAILURE)
        }
        other => Err(unexpected(other)),
    }
}

/// Says the box's name, after giving it `new` if there is one.
pub fn name(socket: &Path, new: Option<String>) -> Done {
    let request = new.map_or(Request::Name {}, |name| Request::SetName { name });
    match ask(socket, &request)? {
        Response::Name { name } => {
            println!("{}", name.unwrap_or_else(|| "not named yet".into()));
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unexpected(other)),
    }
}

/// `pipeos role` and `pipeos role NAME`: what this box does in a team, and
/// giving it a role, or `none`.
pub fn role(socket: &Path, new: Option<&str>) -> Done {
    let (id, members) = match ask(socket, &Request::Cluster {})? {
        Response::Cluster { id, members, .. } => (id, members),
        other => return Err(unexpected(other)),
    };
    let mut role = members.get(&id).and_then(|member| member.role);
    if let Some(new) = new {
        role = cluster::Role::named(new);
        if role.is_none() && new != "none" {
            eprintln!("pipeos: a role is coordinator, builder, tester, runner, tester-and-runner or none, not {new}");
            return Err(ExitCode::FAILURE);
        }
        match ask(socket, &Request::GiveRole { id, role })? {
            Response::Cluster { .. } => {}
            other => return Err(unexpected(other)),
        }
    }
    println!("{}", role.map_or("none", cluster::Role::name));
    Ok(ExitCode::SUCCESS)
}

/// Asks about the clock, or sets it, and says what it says.
pub fn clock(socket: &Path, request: &Request) -> Done {
    show_clock(ask(socket, request)?)
}

/// Prints what is known about the clock. One that cannot be right is a
/// failure.
fn show_clock(answer: Response) -> Done {
    let Response::Clock { now, last_set, wrong } = answer else {
        return Err(unexpected(answer));
    };
    let time = |seconds: u64| {
        let (hour, minute) = (seconds / 3600 % 24, seconds / 60 % 60);
        format!("{} {hour:02}:{minute:02} UTC", release::list::Day::from_clock(seconds))
    };
    let set = last_set.map_or("never set".into(), |set| format!("last set {}", time(set)));
    println!("clock     {}, {set}", time(now));
    Ok(match wrong {
        Some(why) => {
            println!("clock     wrong: {why}");
            ExitCode::FAILURE
        }
        None => ExitCode::SUCCESS,
    })
}

pub fn dashboard(socket: &Path, secure: SocketAddr, plain: SocketAddr) -> Done {
    crate::web::serve(socket, secure, plain).map_err(|e| {
        eprintln!("pipeos: the dashboard cannot be served: {e}");
        ExitCode::FAILURE
    })?;
    Ok(ExitCode::SUCCESS)
}

/// `pipeos usage`: the figures of the Usage page.
pub fn usage(socket: &Path) -> Done {
    use crate::usage::{LEFT_OUT, PRICE, amount, cost, role};
    let answer = ask(socket, &Request::Usage {})?;
    let Response::Usage {
        assistant,
        zone,
        today,
        month,
        jobs,
    } = answer
    else {
        return Err(unexpected(answer));
    };
    if !assistant {
        println!("The assistant is off. An Owner turns it on, on the Secrets page.");
    }
    println!("today       {} ({})", cost(&today), amount(&today));
    println!("this month  {} ({})", cost(&month), amount(&month));
    for one in jobs {
        let (job, part) = (one.job, role(&one.role));
        println!("job {job}, {part}: {} ({})", cost(&one.month), amount(&one.month));
    }
    println!("{PRICE} {LEFT_OUT} Days are counted by {zone} time.");
    Ok(ExitCode::SUCCESS)
}

pub fn write_out(socket: &Path) -> Done {
    match ask_within(socket, &Request::WriteOut {}, door::HEALTH_LIMIT)? {
        Response::WrittenOut {} => {
            println!("written to the box's disk");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unexpected(other)),
    }
}

/// `pipeos tools`, `pipeos tools on [FROM]` and `pipeos tools off`: whether
/// the box has its build tools, fetching them, and removing them.
pub fn tools(socket: &Path, word: Option<&str>, from: Option<&str>) -> Done {
    let door = crate::asks::Asks::at(socket);
    let ask = |request: &door::Request, limit| door.ask_within(request, limit);
    if let (Some("on"), None, Ok((_, incoming, _))) = (word, from, crate::fetched::tools(&ask))
        && !super::fetches_here(&incoming)
    {
        return super::pages::ask(socket, "/secrets/tools", Some(Vec::new()));
    }
    let done = match word {
        None => crate::fetched::tools(&ask)
            .map(|(on, _, _)| format!("the build tools are {}", if on { "on" } else { "off" })),
        Some("on") => crate::fetched::tools_on(&ask, from)
            .map(|files| format!("the build tools are on: cc, make, cargo and rustc, from {files} files of the list")),
        Some("off") => crate::fetched::tools_off(&ask).map(|()| "the build tools are off".to_string()),
        Some(other) => Err(format!("tools is followed by on or off, not {other}")),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            eprintln!("pipeos: {why}");
            Ok(ExitCode::FAILURE)
        }
    }
}

/// `pipeos assistant`, `pipeos assistant on [FROM]` and `pipeos assistant
/// off`, and the same for `pipeos board`: whether the box has the program,
/// fetching it, and removing it.
pub fn fetched(socket: &Path, program: door::Program, word: Option<&str>, from: Option<&str>) -> Done {
    let door = crate::asks::Asks::at(socket);
    let ask = |request: &door::Request, limit| door.ask_within(request, limit);
    let (what, called) = (program.folder(), program.called());
    if let (Some("on"), None, Ok((_, incoming))) = (word, from, crate::fetched::state(&ask, program))
        && !super::fetches_here(&incoming)
    {
        let button = match program {
            door::Program::Claude => "/secrets/assistant",
            door::Program::Pipe => "/secrets/board",
        };
        return super::pages::ask(socket, button, Some(Vec::new()));
    }
    let done = match word {
        None => crate::fetched::state(&ask, program).map(|(version, _)| match version {
            Some(version) => format!("the {what} is on: {called} {version}"),
            None => format!("the {what} is off"),
        }),
        Some("on") => {
            crate::fetched::turn_on(&ask, program, from).map(|version| format!("the {what} is on: {called} {version}"))
        }
        Some("off") => crate::fetched::turn_off(&ask, program).map(|()| format!("the {what} is off")),
        Some(other) => Err(format!("{what} is followed by on or off, not {other}")),
    };
    match done {
        Ok(said) => {
            println!("{said}");
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            eprintln!("pipeos: {why}");
            Err(ExitCode::FAILURE)
        }
    }
}

/// `pipeos remote`, `pipeos remote on KEYFILE` and `pipeos remote off`:
/// whether this box can be managed over ssh, and turning that on for the
/// one public key in KEYFILE, or off.
pub fn remote(socket: &Path, word: Option<&str>, file: Option<&str>) -> Done {
    let failed = |why: String| {
        eprintln!("pipeos: {why}");
        ExitCode::FAILURE
    };
    let request = match (word, file) {
        (None, _) => Request::Remote {},
        (Some("off"), None) => Request::SetRemote { key: None },
        (Some("on"), Some(file)) => {
            let key = std::fs::read_to_string(file).map_err(|e| failed(format!("{file}: {e}")))?;
            Request::SetRemote { key: Some(key) }
        }
        _ => {
            return Err(failed(
                "remote is followed by nothing, by off, or by on and the file with one public key".into(),
            ));
        }
    };
    match ask(socket, &request)? {
        Response::Remote { key: None } => println!("off"),
        Response::Remote { key: Some(key) } => println!("on, for the key {key}\nlog in as the user manage"),
        other => return Err(unexpected(other)),
    }
    Ok(ExitCode::SUCCESS)
}

/// Where the dashboard writes what it has to say about itself.
const DASHBOARD_LOG: &str = "/run/pipeos/dashboard.log";

/// `pipeos log`: the last of what the dashboard wrote about itself. (What
/// `pipeosd` writes goes to the box's screen.)
pub fn log() -> Done {
    let text = std::fs::read_to_string(DASHBOARD_LOG).map_err(|e| {
        eprintln!("pipeos: {DASHBOARD_LOG}: {e}");
        ExitCode::FAILURE
    })?;
    let lines: Vec<&str> = text.lines().collect();
    for line in &lines[lines.len().saturating_sub(200)..] {
        println!("{line}");
    }
    Ok(ExitCode::SUCCESS)
}
