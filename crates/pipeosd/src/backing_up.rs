//! This box's backups: when one is made, onto which drive, what it holds, and bringing a box back from one.

use door::Response;

use crate::{
    Settings, accounts, backup, clock, close_directories, health, installer, jobs, membership, name, notices, places,
    state, updating, with_code_for_volume, write_out,
};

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
