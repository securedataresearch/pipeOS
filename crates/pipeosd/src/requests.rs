//! What each request on the door's list does: one arm for each, which asks
//! the module that knows about it and turns what it said into an answer.

use std::path::Path;
use std::thread;
use std::time::Duration;

use door::{Request, Response};

use crate::{
    Settings, accounts, back_up, backup, bring_back, certificates, clock, close_directories, devices, drafts, fetched,
    given, hardware, health, installer, job_requests, jobs, keep_backup_key, look_at_backup, make_stick, membership,
    name, netboot, notices, offers, places, power, remote, resident, restart, results, run_dir, screen,
    started_as_installer, state, team, the_chip, the_clock, the_offer, tools, updating, usage, volume,
    with_code_for_volume, write_out,
};

/// What a program on a computer says when it is asked to shut down or
/// restart.
const NOT_A_BOX: &str = "this member of the cluster is a program on a computer and not a box: it is stopped on that \
                         computer, where it was started";
/// What a program on a computer says to work it is asked to do.
const NO_WORK: &str = "this member of the cluster is a program on a computer and not a box: it holds the cluster and \
                       starts machines, and does no work. Jobs run on the boxes, and its version is the one it was started with";

/// The whole of what `pipeosd` can do. One arm per request on the list.
pub fn carry_out(request: &Request, settings: &Settings) -> Response {
    carried_out(request, settings).unwrap_or_else(|reason| Response::Refused { reason })
}

/// What was asked, done; or in words why it was not. Each request has an arm
/// of its own, and none is "anything else": one that is new is a mistake the
/// compiler finds, and not a job removed.
fn carried_out(request: &Request, settings: &Settings) -> Result<Response, String> {
    let data = &settings.data_volume;
    let members = || membership::Cluster::of(state::State::at(&settings.state_dir));
    let mounted = || health::data_volume_is_mounted(&places(settings));
    // a program on a computer that is not a box holds its cluster, and is
    // no place to run a job or to write a system to
    if settings.no_work
        && matches!(
            request,
            Request::Update { .. }
                | Request::Install {}
                | Request::GoBack {}
                | Request::RunJob { .. }
                | Request::SetJob { .. }
                | Request::StartDraft { .. }
                | Request::AskForJob { .. }
                | Request::AskTeam { .. }
        )
    {
        return Err(NO_WORK.into());
    }
    if settings.no_work && matches!(request, Request::Power { .. }) {
        return Err(NOT_A_BOX.into());
    }
    Ok(match request {
        Request::Version {} => Response::Version {
            version: release::Version::built_as_text(),
        },
        Request::HardwareFacts {} => hardware::facts(&settings.sys_root),
        Request::Volume {} => Response::Volume {
            state: volume::state(run_dir(settings)),
            code: volume::Volume::running(the_chip(settings), run_dir(settings))
                .is_some_and(|volume| volume.has_code()),
        },
        Request::OpenVolume { code } => {
            let volume = volume::Volume::locked(the_chip(settings), run_dir(settings))
                .ok_or("this box's data volume is not locked")?;
            volume.take_over(&accounts::as_made(code.text())?)?;
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(2));
                restart("the data volume opens on this machine from now on");
            });
            Response::VolumeOpened {}
        }
        Request::Update { file } => written(updating::update(Path::new(file), settings)?),
        Request::Install {} => written(updating::install(settings)?),
        Request::GoBackPlan {} => {
            let (slot, version, lost) = updating::go_back_plan(settings)?;
            Response::GoBackPlan {
                slot: slot.letter().into(),
                version,
                lost,
            }
        }
        Request::GoBack {} => {
            let (slot, version) = updating::go_back(settings)?;
            Response::GoingBack {
                slot: slot.letter().into(),
                version,
            }
        }
        Request::Power { how } => {
            power::go(*how, &settings.sys_root)?;
            Response::PowerGoing {}
        }
        Request::Versions {} => updating::versions(settings),
        Request::Page { path, form } => Response::Page {
            said: resident::page(&settings.socket, path, form.as_deref())?,
        },
        Request::ResidentManages {} => Response::ResidentManages {
            on: resident::manages(&settings.state_dir),
        },
        Request::SetResidentManages { on } => {
            mounted()?;
            Response::ResidentManages {
                on: resident::set_manages(&settings.state_dir, *on)?,
            }
        }
        Request::Devices {} => devices_now(settings),
        Request::SetDevice { key, say } => {
            mounted()?;
            devices::set(&settings.data_volume, &settings.state_dir, key, *say)?;
            devices_now(settings)
        }
        Request::Remote {} => Response::Remote {
            key: remote::key(&settings.state_dir),
        },
        Request::SetRemote { key } => {
            mounted()?;
            Response::Remote {
                key: remote::set(&settings.state_dir, key.as_deref())?,
            }
        }
        Request::NoDisk {} => Response::NoDisk {
            none: netboot::has_no_disk(&settings.command_line),
        },
        Request::Pass {} => Response::Pass {
            pass: netboot::pass(&settings.state_dir),
        },
        Request::MakePass { machines, hours } => {
            mounted()?;
            Response::Pass {
                pass: Some(netboot::make_pass(&settings.state_dir, *machines, *hours)?),
            }
        }
        Request::EndPass {} => {
            netboot::end_pass(&settings.state_dir)?;
            Response::Pass { pass: None }
        }
        Request::PassProof { tied } => Response::PassProof {
            proof: netboot::shown(&settings.command_line, tied),
        },
        Request::Netboot {} => Response::Netboot {
            on: netboot::is_on(&settings.state_dir),
        },
        Request::SetNetboot { on } => {
            mounted()?;
            if *on && netboot::has_no_disk(&settings.command_line) {
                return Err("this machine has no disk, so it has no system to hand to another".into());
            }
            // the list first: it is what every box goes by, and this box's
            // own switch follows it
            membership::set_serving(state::State::at(&settings.state_dir), *on)?;
            Response::Netboot {
                on: netboot::set(&settings.state_dir, *on)?,
            }
        }
        Request::Name {} => name(settings),
        Request::SetName { name: new } => {
            // or it is written to the memory the box runs from, and lost
            mounted()?;
            members().name_this_box(new)?;
            name(settings)
        }
        Request::WriteOut {} => {
            clock::look(&settings.state_dir);
            write_out(settings)?;
            Response::WrittenOut {}
        }
        Request::Sticks {} => Response::Sticks {
            sticks: installer::offered(
                &updating::own_stick(settings)?,
                &settings.mounts,
                started_as_installer(settings),
            )?,
        },
        Request::MakeStick { stick, name } => {
            make_stick(stick, name.as_deref(), settings)?;
            Response::StickMade {}
        }
        Request::Keys {} => {
            close_directories(settings)?;
            the_keys(data)
        }
        Request::SetKey { name, value } => {
            close_directories(settings)?;
            jobs::set_key(data, name, Some(value.text()))?;
            jobs::stop_kept_handed(data, name);
            the_keys(data)
        }
        Request::RemoveKey { name } => {
            close_directories(settings)?;
            jobs::set_key(data, name, None)?;
            jobs::stop_kept_handed(data, name);
            the_keys(data)
        }
        Request::TakeKey { from, name, value } => {
            close_directories(settings)?;
            take_key(from, name, value.as_ref().map(door::Secret::text), settings)?;
            the_keys(data)
        }
        Request::Team {} => {
            close_directories(settings)?;
            the_team(data)
        }
        Request::AskTeam {
            text,
            repository,
            branch,
            person_merges,
            by,
        } => {
            close_directories(settings)?;
            let how = team::How {
                repository,
                branch,
                person_merges: *person_merges,
            };
            team::ask(data, text, &how, by)?;
            the_team(data)
        }
        Request::Usage {} => {
            close_directories(settings)?;
            the_usage(settings)?
        }
        Request::JobRequests {} => {
            close_directories(settings)?;
            the_job_requests(data)?
        }
        Request::AskForJob { name, words, by } => {
            close_directories(settings)?;
            job_requests::ask(data, name, words, by, clock::now())?;
            the_job_requests(data)?
        }
        Request::AnswerRequest { id, yes, words, by } => {
            close_directories(settings)?;
            job_requests::answer(data, *id, *yes, words, by, clock::now())?;
            the_job_requests(data)?
        }
        Request::Fetched { program } => {
            close_directories(settings)?;
            the_program(data, *program)
        }
        Request::KeepFetched {
            program,
            version,
            checksum,
        } => {
            close_directories(settings)?;
            fetched::keep(data, *program, version, checksum)?;
            the_program(data, *program)
        }
        Request::RemoveFetched { program } => {
            close_directories(settings)?;
            fetched::remove(data, *program)?;
            the_program(data, *program)
        }
        Request::BuildTools {} => {
            close_directories(settings)?;
            the_build_tools(settings)?
        }
        Request::KeepBuildTools {} => {
            close_directories(settings)?;
            tools::keep(data, &settings.build_tools)?;
            the_build_tools(settings)?
        }
        Request::RemoveBuildTools {} => {
            close_directories(settings)?;
            tools::remove(data)?;
            the_build_tools(settings)?
        }
        Request::Backup {} => Response::Backup {
            ready: backup::has_key(data),
            last: backup::last(data).map(|last| door::BackupRun {
                at: last.at,
                problem: last.problem,
                good: last.good,
            }),
            // a box with no drive to offer still says how the last one went
            drives: updating::own_stick(settings)
                .and_then(|own| installer::sticks(&own, &settings.mounts))
                .unwrap_or_default(),
            time: backup::chosen(&state::State::at(&settings.state_dir)).map(|chosen| chosen.when),
        },
        Request::SetBackupTime { hour, minute, zone } => {
            mounted()?;
            backup::choose(
                &state::State::at(&settings.state_dir),
                *hour,
                *minute,
                zone,
                clock::now(),
            )?;
            Response::BackupTimeSet {}
        }
        Request::BackUp { drive } => {
            // written down also when it failed
            let done = back_up(drive, settings);
            backup::note(data, clock::now(), &done);
            notices::look(settings);
            done?;
            Response::BackedUp {}
        }
        Request::LookAtBackup { drive, code } => look_at_backup(drive, code.text(), settings)?,
        Request::BringBack { drive, code, copies } => {
            let back = bring_back(drive, code.text(), copies, settings)?;
            // what this pipeosd holds in memory is the box that was here
            thread::spawn(|| {
                thread::sleep(Duration::from_secs(2));
                restart("a backup was brought back");
            });
            back
        }
        Request::Offer {} => the_offer(settings),
        Request::LabBox { on } => {
            mounted()?;
            offers::set_lab(&settings.state_dir, *on)?;
            the_offer(settings)
        }
        Request::AcceptList { list, signature } => {
            let keys = release::signature::Keys::read(&settings.release_keys)
                .map_err(|e| format!("this version's release keys cannot be read: {e}"))?;
            mounted()?;
            offers::accept(&settings.state_dir, &keys, list, signature)?;
            the_offer(settings)
        }
        Request::AcceptWords { words, signature } => {
            let keys = release::signature::Keys::read(&settings.release_keys)
                .map_err(|e| format!("this version's release keys cannot be read: {e}"))?;
            mounted()?;
            let running = release::Version::built_as();
            offers::accept_words(&settings.state_dir, &keys, running, words, signature)?;
            the_offer(settings)
        }
        Request::Clock {} => the_clock(settings),
        Request::SetClock { seconds } => {
            clock::set(&settings.state_dir, *seconds)?;
            the_clock(settings)
        }
        Request::Jobs {} => {
            close_directories(settings)?;
            Response::Jobs {
                jobs: jobs::list(data, &settings.working)?,
                results: results::folder(data).display().to_string(),
            }
        }
        Request::Script { job } => Response::Script {
            script: with_jobs(job, settings, |data| jobs::script(data, job))?,
            printed: jobs::printed(data, job),
        },
        Request::Draft {} => {
            close_directories(settings)?;
            the_draft(data)?
        }
        Request::StartDraft {
            name,
            task,
            wanted,
            files,
            by,
        } => {
            close_directories(settings)?;
            let new = drafts::New {
                name,
                task,
                wanted,
                files,
            };
            drafts::start(data, &new, by, &settings.working)?;
            the_draft(data)?
        }
        Request::SendDraft { id } => {
            close_directories(settings)?;
            drafts::send(data, *id, &settings.working, &settings.egress_test)?;
            the_draft(data)?
        }
        Request::AllowDraftSite { id, site, by } => {
            close_directories(settings)?;
            drafts::allow(data, *id, site, by)?;
            the_draft(data)?
        }
        Request::AddDraft { id, by } => {
            close_directories(settings)?;
            drafts::add(data, *id, by, &settings.working)?;
            the_draft(data)?
        }
        Request::DropDraft {} => {
            close_directories(settings)?;
            drafts::forget(data, &settings.working)?;
            the_draft(data)?
        }
        Request::RunJob { job } => {
            let jobs::Ran { code, output } = with_jobs(job, settings, |data| {
                jobs::run(data, job, door::JOB_LIMIT, &settings.working, &settings.egress_test)
            })?;
            Response::JobRan { code, output }
        }
        Request::SetJob { job, script, new } => saved(job, settings, |data| jobs::set(data, job, script, *new))?,
        Request::SetSchedule { job, when } => {
            saved(job, settings, |data| jobs::set_schedule(data, job, when.as_ref()))?
        }
        Request::SetTrusted { job, trusted, by } => {
            saved(job, settings, |data| jobs::set_trusted(data, job, *trusted, by))?
        }
        Request::SetToFiles { job, to_files, by } => {
            saved(job, settings, |data| jobs::set_to_files(data, job, *to_files, by))?
        }
        Request::SetKept { job, kept, keys, by } => {
            saved(job, settings, |data| jobs::set_kept(data, job, *kept, keys, by))?
        }
        Request::SetEgress {
            job,
            hosts,
            max_bytes,
            by,
        } => saved(job, settings, |data| jobs::set_egress(data, job, hosts, *max_bytes, by))?,
        Request::SetJobLan { job, allow_lan, by } => {
            saved(job, settings, |data| jobs::set_allow_lan(data, job, *allow_lan, by))?
        }
        Request::SetJobTls12 { job, allow_tls12, by } => {
            saved(job, settings, |data| jobs::set_allow_tls12(data, job, *allow_tls12, by))?
        }
        Request::Decide { job, run, approve, by } => saved(job, settings, |data| {
            let now = clock::look(&settings.state_dir).now;
            let to_files = jobs::goes_to_files(data, job);
            results::decide(data, job, *run, *approve, to_files, by, now)
        })?,
        Request::ClearResults { job, before, by } => saved(job, settings, |data| {
            let now = clock::look(&settings.state_dir).now;
            results::clear(data, job, *before, by, now)
        })?,
        Request::RemoveJob { job } => saved(job, settings, |data| jobs::remove(data, job, &settings.working))?,
        Request::Certificates {} => {
            let made = mounted().and_then(|()| certificates::all(&state::State::at(&settings.state_dir)));
            // a box without its volume says something else there
            if !volume::state(run_dir(settings)).is_some_and(door::VolumeState::is_shut) {
                screen::say(made.as_ref().err().map(String::as_str));
            }
            Response::Certificates { certificates: made? }
        }
        Request::Identity {}
        | Request::Cluster {}
        | Request::AddMember { .. }
        | Request::RenameMember { .. }
        | Request::RemoveMember { .. }
        | Request::LeftSeen {}
        | Request::GiveRole { .. }
        | Request::MakeTeam {}
        | Request::MergeMembers { .. }
        | Request::Seen { .. }
        | Request::SharedAuthority { .. }
        | Request::TakeAuthority { .. }
        | Request::JoinToWork { .. }
        | Request::Join { .. } => {
            // the dashboard asks for its keys first, and waits here too
            mounted().inspect_err(|why| screen::say(Some(why)))?;
            if matches!(request, Request::Join { .. })
                && volume::state(run_dir(settings)).is_some_and(door::VolumeState::is_shut)
            {
                return Err("that box is locked, or its security chip is off, and it would keep nothing".into());
            }
            if settings.no_work {
                membership::set_no_work(state::State::at(&settings.state_dir))?;
            }
            // a machine nobody chose is added only by this box's pass
            let works_until = match request {
                Request::AddMember { pass: Some(shown), .. } => Some(netboot::lets_in(&settings.state_dir, shown)?),
                _ => None,
            };
            let answer = membership::answer_with(request, state::State::at(&settings.state_dir), works_until)?;
            if works_until.is_some() {
                netboot::count(&settings.state_dir)?;
            }
            // a list that came from another box may say that another one
            // starts the machines with no disk now, or that none does
            if matches!(request, Request::MergeMembers { .. } | Request::Join { .. })
                && netboot::is_on(&settings.state_dir)
                && !membership::serves_here(state::State::at(&settings.state_dir))?
            {
                // the list is taken in whether or not the service stops
                if let Err(why) = netboot::set(&settings.state_dir, false) {
                    eprintln!("pipeosd: {why}");
                }
            }
            answer
        }
        Request::Given { .. } | Request::NoteTakenOut { .. } | Request::TakenOut {} | Request::TakenOutDone { .. } => {
            mounted()?;
            given::answer(request, &state::State::at(&settings.state_dir))?
        }
        Request::ShowDigits { digits } => {
            let digits = digits % 1_000_000;
            eprintln!(
                "pipeosd: a box on this network may ask this one to join it; its page shows {:03} {:03}",
                digits / 1000,
                digits % 1000
            );
            Response::Shown {}
        }
        Request::Accounts {}
        | Request::FirstOwner { .. }
        | Request::SignIn { .. }
        | Request::Recover { .. }
        | Request::NewRecoveryCode {}
        | Request::RecoveryCodeKept {}
        | Request::AddAccount { .. }
        | Request::SetRole { .. }
        | Request::SetPassword { .. }
        | Request::RemoveAccount { .. }
        | Request::CopyOfAccount { .. }
        | Request::SetCopies { .. }
        | Request::TakeAccount { .. }
        | Request::DropAccount { .. } => about_accounts(request, settings)?,
        Request::Health {} => {
            let verdict = health::verdict(health::checks(&places(settings)), settings.health_limit);
            notices::heard(settings, &verdict);
            Response::Health { verdict }
        }
        Request::Notices { person } => the_notices(settings, person, None)?,
        Request::NoticesSeen { person, upto } => the_notices(settings, person, Some(*upto))?,
        Request::SilentBoxes { names } => {
            notices::silent(settings, names)?;
            Response::Notices {
                notices: Vec::new(),
                seen: 0,
            }
        }
    })
}

fn written((slot, version): (release::grubenv::Slot, String)) -> Response {
    Response::Written {
        slot: slot.letter().into(),
        version,
    }
}

/// Changes one job, and says that it is saved.
fn saved(job: &str, settings: &Settings, change: impl FnOnce(&Path) -> Result<(), String>) -> Result<Response, String> {
    with_jobs(job, settings, change)?;
    Ok(Response::JobSaved { job: job.into() })
}

/// Keeps a key another box of the cluster sent, or forgets it as that box did.
fn take_key(from: &str, name: &str, value: Option<&str>, settings: &Settings) -> Result<(), String> {
    // not while that box is being removed
    let _one = membership::one_at_a_time();
    if !membership::Cluster::of(state::State::at(&settings.state_dir)).has_other(from)? {
        return Err("that box is not in the cluster".into());
    }
    // the key for ssh comes the same way, and is not a job's
    if name == door::REMOTE_SHARED_AS {
        return remote::set(&settings.state_dir, value).map(drop);
    }
    jobs::set_key(&settings.data_volume, name, value)?;
    jobs::stop_kept_handed(&settings.data_volume, name);
    let what = if value.is_some() {
        "kept here for"
    } else {
        "forgotten for"
    };
    eprintln!("pipeosd: the key {name} was {what} the box {from}");
    Ok(())
}

fn the_notices(settings: &Settings, person: &str, upto: Option<u64>) -> Result<Response, String> {
    close_directories(settings)?;
    let (notices, seen) = notices::read(settings, person, upto)?;
    Ok(Response::Notices { notices, seen })
}

fn the_keys(data: &Path) -> Response {
    Response::Keys { held: jobs::keys(data) }
}

fn the_team(data: &Path) -> Response {
    let role = jobs::role_of(data, team::JOB).flatten();
    Response::Team {
        role: role.and_then(|role| cluster::Role::named(&role)),
        asked: team::asked(data),
    }
}

fn the_usage(settings: &Settings) -> Result<Response, String> {
    let data = &settings.data_volume;
    if let Err(why) = usage::take_in(data, &settings.working) {
        eprintln!("pipeosd: {why}");
    }
    // the box has one time zone that an Owner chose: the backup's
    let zone = backup::chosen(&state::State::at(&settings.state_dir)).map(|chosen| chosen.when.zone);
    Ok(usage::figures(
        &settings.working,
        fetched::version(data, door::Program::Claude).is_some(),
        zone.as_deref(),
        clock::now(),
    ))
}

fn the_program(data: &Path, program: door::Program) -> Response {
    Response::Fetched {
        version: fetched::version(data, program),
        incoming: fetched::incoming(data, program).display().to_string(),
    }
}

fn the_build_tools(settings: &Settings) -> Result<Response, String> {
    let data = &settings.data_volume;
    let listed = tools::listed(&settings.build_tools)?;
    Ok(Response::BuildTools {
        on: tools::bin(data).is_some(),
        incoming: tools::incoming(data).display().to_string(),
        from: listed.into_iter().map(|one| one.from).collect(),
    })
}

/// The requests about accounts. Without its data volume a box cannot see who
/// its Owner is, and says so: it must not be taken for one that nobody has.
fn about_accounts(request: &Request, settings: &Settings) -> Result<Response, String> {
    health::data_volume_is_mounted(&places(settings))?;
    let accounts = accounts::Accounts::of(state::State::at(&settings.state_dir));
    // not while that box is being removed: for as long as what is returned is held
    let for_a_member = |other: &str| {
        let one = membership::one_at_a_time();
        if membership::Cluster::of(state::State::at(&settings.state_dir)).has_other(other)? {
            Ok(one)
        } else {
            Err("that box is not in the cluster".to_string())
        }
    };
    match request {
        Request::FirstOwner { name, password } => {
            // a machine with no disk is nobody's own box: it would forget
            // its Owner when it stops. An Owner of a cluster accepts it
            if netboot::has_no_disk(&settings.command_line) {
                return Err("this machine has no disk and keeps nothing: an Owner accepts it into a cluster".into());
            }
            // not while the box joins a cluster
            let _one = membership::one_at_a_time();
            // through it a stranger would be an Owner of the whole cluster
            if membership::Cluster::of(state::State::at(&settings.state_dir)).has_others()? {
                return Err("this box is in a cluster, and nobody has an account on it yet".into());
            }
            let code = accounts::new_code()?;
            with_code_for_volume(settings, code.text(), || accounts.first_owner(name, password, &code))?;
            keep_backup_key(settings, &code);
            return Ok(Response::RecoveryCode { code });
        }
        Request::NewRecoveryCode {} => {
            let code = accounts::new_code()?;
            with_code_for_volume(settings, code.text(), || accounts.change_recovery_code(&code))?;
            keep_backup_key(settings, &code);
            return Ok(Response::RecoveryCode { code });
        }
        Request::SignIn { name, password, from } => {
            let account = accounts.sign_in(name, password, *from)?;
            return Ok(Response::SignedIn { account });
        }
        Request::Recover { code, name, password } => accounts.recover(code, name, password)?,
        Request::RecoveryCodeKept {} => accounts.code_is_kept()?,
        Request::AddAccount { name, role, password } => accounts.add(name, *role, password)?,
        Request::SetRole { name, role } => accounts.set_role(name, *role)?,
        Request::SetPassword { name, password } => accounts.set_password(name, password)?,
        Request::RemoveAccount { name } => accounts.remove(name)?,
        Request::SetCopies { name, to } => accounts.set_copies(name, to)?,
        Request::CopyOfAccount { name, to } => {
            let _one = for_a_member(to)?;
            let account = accounts.copy_of(name)?;
            // written down before it leaves: it may be there from now on
            let state = state::State::at(&settings.state_dir);
            given::add(&state, to, std::slice::from_ref(&account.name), &[])?;
            return Ok(Response::AccountCopy { account });
        }
        Request::TakeAccount { from, account } => {
            let _one = for_a_member(from)?;
            accounts.take(from, account)?;
            eprintln!(
                "pipeosd: the account of {:?} was copied here from the box {from}",
                account.name
            );
        }
        Request::DropAccount { from, name } => {
            let _one = for_a_member(from)?;
            accounts.drop_copied(from, name)?;
            eprintln!("pipeosd: a copied account was taken away by the box {from}");
        }
        Request::Accounts {} => {}
        _ => return Err("that is not a request about accounts".into()),
    }
    let (accounts, recovered, code_kept) = accounts.list()?;
    Ok(Response::Accounts {
        accounts,
        recovered,
        code_kept,
    })
}

/// Does `work` for a job, on a data volume that is mounted and whose other
/// directories are closed to the job; otherwise says why not.
fn with_jobs<T>(job: &str, settings: &Settings, work: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    if !state::is_a_box_name(job) {
        return Err(
            "a job's name is 1 to 63 letters a to z, digits and hyphens, with no spaces, and does not begin or \
             end with a hyphen"
                .into(),
        );
    }
    close_directories(settings)?;
    work(&settings.data_volume)
}

fn the_draft(data: &Path) -> Result<Response, String> {
    let assistant = fetched::version(data, door::Program::Claude).is_some();
    let draft = if assistant { drafts::current(data)? } else { None };
    Ok(Response::Draft {
        assistant,
        draft: draft.map(Box::new),
    })
}

fn the_job_requests(data: &Path) -> Result<Response, String> {
    Ok(Response::JobRequests {
        requests: job_requests::all(data)?,
    })
}

fn devices_now(settings: &Settings) -> Response {
    let (waiting, allowed, refused) = devices::list(&settings.data_volume, &settings.state_dir);
    Response::Devices {
        waiting,
        allowed,
        refused,
    }
}
