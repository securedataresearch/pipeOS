//! Writes a directory as the start-up image: a cpio archive that is the
//! same bytes every time (see `release::cpio`). Used by the release build,
//! not installed on a box.
//!
//! `pipeos-cpio DIRECTORY TIME ARCHIVE`: everything under DIRECTORY, each
//! entry stamped TIME (seconds since 1970), written to ARCHIVE.

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [directory, time, archive] = arguments.as_slice() else {
        eprintln!("usage: pipeos-cpio DIRECTORY TIME ARCHIVE");
        return ExitCode::from(2);
    };
    let Ok(time) = time.parse::<u32>() else {
        eprintln!("pipeos-cpio: '{time}' is not a time in seconds since 1970");
        return ExitCode::from(2);
    };
    let written =
        release::cpio::read_tree(Path::new(directory)).and_then(|entries| release::cpio::archive(&entries, time));
    let bytes = match written {
        Ok(bytes) => bytes,
        Err(e) => {
            eprintln!("pipeos-cpio: {e}");
            return ExitCode::FAILURE;
        }
    };
    if let Err(e) = std::fs::write(archive, bytes) {
        eprintln!("pipeos-cpio: {archive}: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
