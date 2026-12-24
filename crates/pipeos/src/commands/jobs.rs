//! Jobs: giving one its script, and running it.

use std::path::Path;
use std::process::ExitCode;

use door::{Request, Response, When};

use super::{Done, ask, ask_within, unexpected};

/// Gives the job the script in `file`. With `new` there must be no job of
/// that name yet, as for the dashboard's "New job".
pub fn set(socket: &Path, job: &str, file: &str, new: bool) -> Done {
    let script = std::fs::read_to_string(file).map_err(|e| {
        eprintln!("pipeos: {file} cannot be read: {e}");
        ExitCode::FAILURE
    })?;
    door::check_script(&script).map_err(|reason| unexpected(Response::Refused { reason }))?;
    let job = door::job_name(job);
    match ask(socket, &Request::SetJob { job, script, new })? {
        Response::JobSaved { job } => {
            println!("{job}: saved");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unexpected(other)),
    }
}

/// Runs a job now. It fails if the job did.
pub fn run(socket: &Path, job: String) -> Done {
    match ask_within(socket, &Request::RunJob { job }, door::JOB_LIMIT + 2 * door::TIMEOUT)? {
        Response::JobRan { code, output } => {
            println!("{}", output.trim_end_matches('\n'));
            Ok(if code == Some(0) {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        other => Err(unexpected(other)),
    }
}

/// What was typed after a job's name: days, a time and a zone, or `never`.
pub fn when(words: &[String]) -> Result<Option<When>, String> {
    const DAYS: [&str; 7] = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let usage = "schedule needs a job, days, a time and a time zone, such as: report mon,fri 16:00 Europe/London";
    let (days, time, zone) = match words {
        [never] if never == "never" => return Ok(None),
        [days, time, zone] => (days, time, zone),
        _ => return Err(usage.into()),
    };
    let number = |day: &str| {
        DAYS.iter()
            .position(|one| *one == day)
            .and_then(|at| u8::try_from(at).ok())
    };
    let days: Option<Vec<u8>> = days.split(',').map(number).collect();
    let (Some(days), Some((hour, minute))) = (days, door::job_time(time)) else {
        return Err(usage.into());
    };
    Ok(Some(When {
        days,
        hour,
        minute,
        zone: zone.trim().into(),
    }))
}

/// Has a job run by itself at these times, or never.
pub fn schedule(socket: &Path, job: &str, when: Option<When>) -> Done {
    let job = door::job_name(job);
    ask(socket, &Request::SetSchedule { job, when }).and_then(saved)
}

/// Takes a job away.
pub fn remove(socket: &Path, job: String) -> Done {
    ask(socket, &Request::RemoveJob { job }).and_then(saved)
}

fn saved(answer: Response) -> Done {
    match answer {
        Response::JobSaved { job } => {
            println!("{job}: done");
            Ok(ExitCode::SUCCESS)
        }
        other => Err(unexpected(other)),
    }
}

/// Every job, in a line each.
pub fn list(socket: &Path) -> Done {
    let jobs = match ask(socket, &Request::Jobs {})? {
        Response::Jobs { jobs, .. } => jobs,
        other => return Err(unexpected(other)),
    };
    for job in jobs {
        let next = job.next.unwrap_or_else(|| "no schedule".into());
        let last = match job.runs.first() {
            None => "has not run".into(),
            Some(run) => format!("last {}: {}", run.at, run.problem.as_deref().unwrap_or("worked")),
        };
        println!("{}  next: {next}  {last}", job.name);
    }
    Ok(ExitCode::SUCCESS)
}

/// Sets the sites a job may reach.
pub fn egress(socket: &Path, job: String, hosts_arg: &str) -> Done {
    let hosts: Vec<String> = if hosts_arg == "none" {
        Vec::new()
    } else {
        hosts_arg
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_ascii_lowercase)
            .collect()
    };
    ask(
        socket,
        &Request::SetEgress {
            job,
            hosts,
            max_bytes: None,
            by: "owner".into(),
        },
    )
    .and_then(saved)
}

/// Allows or blocks RFC1918 local-network addresses for a job.
pub fn egress_lan(socket: &Path, job: String, mode: &str) -> Result<Done, String> {
    let allow_lan = match mode {
        "allow" => true,
        "block" => false,
        _ => return Err("egress-lan takes `allow` or `block`".into()),
    };
    Ok(ask(
        socket,
        &Request::SetJobLan {
            job,
            allow_lan,
            by: "owner".into(),
        },
    )
    .and_then(saved))
}

/// Allows or blocks TLS 1.2 fallback for a job.
pub fn egress_tls12(socket: &Path, job: String, mode: &str) -> Result<Done, String> {
    let allow_tls12 = match mode {
        "allow" => true,
        "block" => false,
        _ => return Err("egress-tls12 takes `allow` or `block`".into()),
    };
    Ok(ask(
        socket,
        &Request::SetJobTls12 {
            job,
            allow_tls12,
            by: "owner".into(),
        },
    )
    .and_then(saved))
}

/// What jobs wait to be allowed, a line each.
pub fn asked(socket: &Path) -> Done {
    let jobs = match ask(socket, &Request::Jobs {})? {
        Response::Jobs { jobs, .. } => jobs,
        other => return Err(unexpected(other)),
    };
    for wanted in jobs.iter().flat_map(crate::wanted::of) {
        println!("{}", wanted.sentence());
    }
    Ok(ExitCode::SUCCESS)
}

/// Lets a job reach a site, as the dashboard's button does.
pub fn allow(socket: &Path, job: &str, site: &str) -> Done {
    let jobs = match ask(socket, &Request::Jobs {})? {
        Response::Jobs { jobs, .. } => jobs,
        other => return Err(unexpected(other)),
    };
    let Some(job) = jobs.iter().find(|one| one.name == job) else {
        eprintln!("pipeos: there is no job {job}");
        return Err(ExitCode::FAILURE);
    };
    let door = crate::asks::Asks::at(socket);
    match crate::wanted::allow(&|request| door.ask(request), job, site, "owner") {
        Ok(()) => {
            println!("{}: done", job.name);
            Ok(ExitCode::SUCCESS)
        }
        Err(why) => {
            eprintln!("pipeos: {why}");
            Err(ExitCode::FAILURE)
        }
    }
}
