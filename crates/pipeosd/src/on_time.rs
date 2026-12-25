//! The jobs' clock: each job is run when its time comes.

use std::sync::Arc;
use std::thread;
use std::time::Duration;

use door::{Request, Response};

use crate::requests::carry_out;
use crate::{
    Settings, clock, close_directories, devices, health, jobs, membership, name, places, resident, state, team, usage,
};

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
                let resident = resident::settle(&settings.data_volume, box_name.as_deref(), &settings.working);
                devices::tell(&settings.data_volume, &settings.state_dir);
                resident.and(team)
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
