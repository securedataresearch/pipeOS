//! Looks for a newer version list, once a day (#456).
//!
//! It fetches two small public files, and two more with what is new (#432), and hands them to `pipeosd`, which
//! takes the list only if both release keys signed it and it is no older
//! than the one the box has. So it does not matter here who answered.
//! Nothing is installed: that is the Owner's to ask for.
//!
//! The fetching is done by the image's own `curl`, so that this program
//! needs no library for encrypted connections. It sends nothing about the
//! box; the other side sees the address the request came from, as with any.

use std::fs::File;
use std::io::Read as _;
use std::path::Path;
use std::process::Command;
use std::thread;
use std::time::Duration;

use door::{Request, Response};

/// Where the lists are: the repository's `version-list` branch, which the
/// workflow that signs them writes.
const HERE: &str = "https://raw.githubusercontent.com/securedataresearch/pipeOS/version-list";

/// No list or signature file is larger.
const LARGEST: &str = "32768";

const HOUR: u64 = 3600;

/// Fetches the list at `from`, or where it is published, and gives it to
/// `pipeosd`.
pub fn once(socket: &Path, from: Option<&str>) -> Result<(), String> {
    let ask = |request: &Request| match door::ask(socket, request) {
        Ok(Response::Refused { reason }) => Err(reason),
        Ok(answer) => Ok(answer),
        Err(e) => Err(format!("pipeosd not reached at {}: {e}", socket.display())),
    };
    newest(ask, from)
}

/// The same, by whoever can `ask` pipeosd. Which of the two lists is fetched
/// is `pipeosd`'s to say: a box of the lab's has another.
pub fn newest(ask: impl Fn(&Request) -> Result<Response, String>, from: Option<&str>) -> Result<(), String> {
    let of_offer = |answer| match answer {
        Response::Offer { lab, .. } => Ok(lab),
        other => Err(format!("pipeosd gave an answer to a different question: {other:?}")),
    };
    let lab = of_offer(ask(&Request::Offer {})?)?;
    let published = format!("{HERE}/{}", if lab { "lab-version-list" } else { "version-list" });
    let at = from.unwrap_or(&published);
    let list = fetch(at, from.is_none())?;
    let signature = fetch(&format!("{at}.sig"), from.is_none())?;
    let offer = ask(&Request::AcceptList { list, signature })?;
    if let Response::Offer {
        newer: Some(newer),
        changes,
        ..
    } = &offer
        && changes.is_empty()
        && let (Some((beside, _)), Ok(newer)) = (at.rsplit_once('/'), newer.parse())
    {
        // a release without words is offered by its number, and that they
        // cannot be had is no failure of the look
        let words = format!("{beside}/{}", release::words::file_name(newer));
        let _ = fetch(&words, from.is_none()).and_then(|text| {
            let signature = fetch(&format!("{words}.sig"), from.is_none())?;
            ask(&Request::AcceptWords { words: text, signature })
        });
    }
    of_offer(offer).map(drop)
}

/// Looks once a day until it is stopped: first within the hour after the
/// start, so that boxes switched on together do not all ask together, and
/// again an hour after a look that failed.
pub fn daily(socket: &Path, from: Option<&str>) -> ! {
    let mut wait = random_below(HOUR);
    loop {
        thread::sleep(Duration::from_secs(wait));
        wait = match once(socket, from) {
            Ok(()) => 23 * HOUR + random_below(2 * HOUR),
            // not on the console: an office without internet is no fault, and
            // the health check says it when the list is out of date
            Err(_) => HOUR,
        };
    }
}

fn fetch(url: &str, encrypted_only: bool) -> Result<String, String> {
    let mut curl = Command::new("curl");
    curl.args(["--fail", "--silent", "--show-error", "--max-time", "60"]);
    curl.args(["--max-filesize", LARGEST]);
    if encrypted_only {
        curl.args(["--proto", "=https"]);
    }
    let said = curl
        .arg(url)
        .output()
        .map_err(|e| format!("curl could not be run: {e}"))?;
    if !said.status.success() {
        let why = String::from_utf8_lossy(&said.stderr);
        return Err(format!("the version list could not be fetched: {}", why.trim()));
    }
    String::from_utf8(said.stdout).map_err(|_| "what was fetched is not a version list".into())
}

/// A number from 0 up to `limit`. Without randomness it is 0, which only
/// means looking at once.
fn random_below(limit: u64) -> u64 {
    let mut bytes = [0; 8];
    let read = File::open("/dev/urandom").and_then(|mut file| file.read_exact(&mut bytes));
    read.map_or(0, |()| u64::from_le_bytes(bytes) % limit)
}
