//! Installs the newest version the box is offered (#376).
//!
//! The Updates page's button and the command `pipeos upgrade` both go
//! through [`once`]. The image and its signature file are fetched here, by a
//! user who is not root, with the image's own `curl`, into a directory that
//! is this user's alone. `pipeosd` then takes the image only if both release
//! keys signed it and it is the one the box's version list names, so it does
//! not matter here who answered. Nothing about the box is sent; the other
//! side sees the address the request came from, as with any.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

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
