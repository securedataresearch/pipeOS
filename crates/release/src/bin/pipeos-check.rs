//! Checks a system image against the release keys, by the rules a box
//! applies (`release::signature`). It is in the start-up image: a box with
//! no disk fetches its system over the network and runs this on it before
//! it starts it (`docs/boot-and-update.md` section 15, #715).
//!
//! `pipeos-check IMAGE KEYS`: whether `IMAGE.sig` makes IMAGE one that both
//! public keys in the directory KEYS signed, as a system image.

use std::fs::{self, File};
use std::path::Path;
use std::process::ExitCode;

use release::signature::{self, Keys, Purpose, SignatureFile};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [image, keys] = arguments.as_slice() else {
        eprintln!("usage: pipeos-check IMAGE KEYS");
        return ExitCode::from(2);
    };
    match check(Path::new(image), Path::new(keys)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("pipeos-check: {why}");
            ExitCode::FAILURE
        }
    }
}

fn check(image: &Path, keys: &Path) -> Result<(), String> {
    let keys = Keys::read(keys).map_err(|e| format!("{}: {e}", keys.display()))?;
    let beside = format!("{}.sig", image.display());
    let bytes = fs::read(&beside).map_err(|e| format!("{beside}: {e}"))?;
    let read = SignatureFile::parse(&bytes, Purpose::Image).map_err(|e| format!("{beside}: {e}"))?;
    let file = File::open(image).map_err(|e| format!("{}: {e}", image.display()))?;
    let (size, sha512) = signature::measure(file).map_err(|e| format!("{}: {e}", image.display()))?;
    read.check(&keys, size, &sha512)
        .map_err(|e| format!("{}: {e}", image.display()))
}
