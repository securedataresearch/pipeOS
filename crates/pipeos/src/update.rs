//! Installs the newest version the box is offered (#376).
//!
//! The Updates page's button and the command `pipeos upgrade` both go
//! through [`once`]. The image and its signature file are fetched here, by a
//! user who is not root, with the image's own `curl`, into a directory that
//! is this user's alone. `pipeosd` then takes the image only if both release
//! keys signed it and it is the one the box's version list names, so it does
//! not matter here who answered. Nothing about the box is sent; the other
//! side sees the address the request came from, as with any.

use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use door::{Request, Response};

use crate::asks::NOT_AN_ANSWER;
use crate::fetched::Ask;

/// Where a release's files are: under `vVERSION/` here.
const RELEASES: &str = "https://github.com/securedataresearch/pipeOS/releases/download";

/// The sites asked, for "What leaves this box": GitHub answers with where
/// it keeps the file.
pub const SITES: &[&str] = &["github.com", "release-assets.githubusercontent.com"];

/// No signature file is larger (`release::signature::LARGEST`).
const LARGEST_SIGNATURE: u64 = 32 * 1024;

/// What is being fetched: the version, its image's file here, and how long
/// that will be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offered {
    pub version: String,
    pub file: PathBuf,
    pub size: u64,
}

/// The newer version the box is offered, if there is one, and where its
/// image is left for `pipeosd`.
pub fn offered(ask: Ask) -> Result<Option<Offered>, String> {
    match ask(&Request::Offer {}, door::TIMEOUT)? {
        Response::Offer {
            newer: Some(version),
            size: Some(size),
            incoming,
            ..
        } => Ok(Some(Offered {
            file: Path::new(&incoming).join(format!("pipeos-{version}.squashfs")),
            version,
            size,
        })),
        Response::Offer { problem: Some(why), .. } => {
            Err(format!("whether there is a newer version is not known: {why}"))
        }
        Response::Offer { .. } => Ok(None),
        _ => Err(NOT_AN_ANSWER.into()),
    }
}

/// Fetches the offered version from its release, or from `from`, and has
/// `pipeosd` write it to the other slot and restart into it. `fetching` is
/// told what is fetched, before the first byte. Gives the version.
pub fn once(ask: Ask, from: Option<&str>, fetching: impl FnOnce(&Offered)) -> Result<String, String> {
    let Some(offered) = offered(ask)? else {
        return Err("there is no newer version to install".into());
    };
    // held until this returns, for the dashboard to see (`on_its_way`)
    let _at_it = offered.file.parent().and_then(at_it);
    fetching(&offered);
    let (version, image) = (&offered.version, &offered.file);
    let at = format!("{}/v{version}/pipeos-{version}.squashfs", from.unwrap_or(RELEASES));
    let mut signature = image.clone().into_os_string();
    signature.push(".sig");
    let signature = PathBuf::from(signature);
    let fetched = fetch(&format!("{at}.sig"), from.is_none(), LARGEST_SIGNATURE, &signature)
        .and_then(|()| fetch(&at, from.is_none(), offered.size, image))
        .and_then(|()| match fs::metadata(image).map(|about| about.len()) {
            Ok(long) if long == offered.size => Ok(()),
            _ => Err("what was fetched is not as long as the version list says the image is".to_string()),
        });
    if let Err(why) = fetched {
        let _ = fs::remove_file(image);
        let _ = fs::remove_file(&signature);
        return Err(format!("version {version} could not be fetched: {why}"));
    }
    // pipeosd removes both files, whatever it finds
    match ask(&Request::Install {}, door::UPDATE_LIMIT)? {
        Response::Written { version, .. } => Ok(version),
        _ => Err(NOT_AN_ANSWER.into()),
    }
}

/// Takes the lock on the folder an image is fetched into. It goes with
/// whoever holds it, so a command that was stopped leaves nothing behind.
fn at_it(incoming: &Path) -> Option<File> {
    let folder = File::open(incoming).ok()?;
    folder.lock().ok()?;
    Some(folder)
}

/// Whether this box is on its way to another version, whoever began it: the
/// pages, or a command typed on the box (#432). That is while one fetches,
/// and from the version being written until the box has restarted into it.
pub fn on_its_way(ask: Ask) -> bool {
    // asked while the box stops too, which is not to be delayed
    const SOON: Duration = Duration::from_secs(1);
    let fetching = match ask(&Request::Offer {}, SOON) {
        Ok(Response::Offer { incoming, .. }) => {
            File::open(incoming).is_ok_and(|folder| matches!(folder.try_lock_shared(), Err(TryLockError::WouldBlock)))
        }
        _ => false,
    };
    fetching
        || matches!(
            ask(&Request::Versions {}, SOON),
            Ok(Response::Versions { running, waiting: Some(waiting), .. }) if waiting != running
        )
}

fn fetch(url: &str, encrypted_only: bool, largest: u64, to: &Path) -> Result<(), String> {
    let _ = fs::remove_file(to);
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--silent", "--show-error", "--location"]);
    curl.args(["--max-time", "3600", "--max-filesize", &largest.to_string()]);
    if encrypted_only {
        curl.args(["--proto", "=https", "--proto-redir", "=https"]);
    }
    let said = curl
        .arg("--output")
        .arg(to)
        .arg(url)
        .output()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if said.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&said.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use door::{Request, Response};

    use super::{at_it, on_its_way};

    #[test]
    fn a_box_is_on_its_way_while_a_command_fetches_and_until_it_has_restarted() {
        let incoming = std::env::temp_dir().join(format!("pipeos-on-its-way-{}", std::process::id()));
        std::fs::create_dir_all(&incoming).unwrap();
        let on_its_way = |waiting: Option<&str>| {
            on_its_way(&|request, _| {
                Ok(match request {
                    Request::Offer {} => Response::Offer {
                        running: "2027.03".into(),
                        newer: None,
                        size: None,
                        incoming: incoming.display().to_string(),
                        signed: None,
                        problem: None,
                    },
                    _ => Response::Versions {
                        running: "2027.03".into(),
                        slot: None,
                        good: None,
                        waiting: waiting.map(Into::into),
                        tried: Vec::new(),
                    },
                })
            })
        };
        assert!(!on_its_way(None));
        let fetching = at_it(&incoming);
        assert!(on_its_way(None));
        drop(fetching);
        assert!(!on_its_way(None));
        assert!(on_its_way(Some("2027.04")));
        // restarted into it: how it is judged is the health check's to say
        assert!(!on_its_way(Some("2027.03")));
        std::fs::remove_dir(&incoming).unwrap();
    }
}
