//! What a box says while it cannot serve its pages yet.
//!
//! The pages need this box's keys and its certificates, and `pipeosd` gives
//! neither while the data volume is not there. Until then nothing can be
//! said over an encrypted connection, so it is said on port 80, in the
//! open: that the box is not ready, why, and which machine it is. None of
//! it is more than the box's first page gives anyone.

use std::net::TcpStream;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crypto::tls::Timed;
use door::{Request, Response};

use super::held;
use super::html::{alone, esc, icon};
use super::http::{Answer, Asked};
use super::pages::{self, hero};
use crate::asks::Asks;

/// The short answer for a program: whether the pages are served, why not,
/// and the version.
pub const READY: &str = "/ready";

/// How long someone has to ask while the box waits, and how soon the page
/// asks again by itself.
const TO_ASK: Duration = Duration::from_secs(5);
const AGAIN: &str = "5";

/// Why the pages are not served yet.
#[derive(Debug)]
pub struct Starting {
    door: Asks,
    why: Mutex<String>,
}

impl Starting {
    pub fn new(door: Asks) -> Self {
        Starting {
            door,
            why: Mutex::new("it has only just started".into()),
        }
    }

    /// Keeps what the box waits for, and writes it down once.
    pub fn waits(&self, for_what: &str, why: &str) {
        let now = format!("{for_what}: {why}");
        let mut said = held(&self.why);
        if *said != now {
            eprintln!("pipeos: the dashboard waits for {now}");
            *said = now;
        }
    }

    /// Answers on port 80 while the box waits.
    pub fn answer(&self, stream: TcpStream) {
        let mut stream = Timed::new(stream, Instant::now() + TO_ASK);
        let Ok(asked) = Asked::read(&mut stream) else {
            return;
        };
        let why = held(&self.why).clone();
        let answer = if asked.path == READY {
            short(Some(&why))
        } else if let Some(file) = pages::file(&asked.path) {
            file
        } else {
            Answer::page(503, page(&why, serial(&self.door).as_deref())).with("Refresh", AGAIN.into())
        };
        let _ = answer.write(&mut stream);
    }
}

/// The machine's serial number, which is on its sticker.
pub fn serial(door: &Asks) -> Option<String> {
    match door.ask(&Request::HardwareFacts {}) {
        Ok(Response::HardwareFacts { serial, .. }) => serial.filter(|serial| !serial.trim().is_empty()),
        _ => None,
    }
}

/// The line that says which machine this is, for the pages a box shows
/// before anyone has named it.
pub fn which(serial: Option<&str>) -> String {
    serial.map_or_else(String::new, |serial| {
        format!(r#"<p class="hint">This machine's serial number: {}</p>"#, esc(serial))
    })
}

/// `why` is what the box waits for, or nothing if its pages are served.
pub fn short(why: Option<&str>) -> Answer {
    let version = release::Version::built_as_text();
    let text = match why {
        None => format!("ready\nversion {version}\n"),
        Some(why) => format!("not ready\nwaits for {why}\nversion {version}\n"),
    };
    Answer::file("text/plain; charset=utf-8", text.into_bytes())
}

fn page(why: &str, serial: Option<&str>) -> String {
    let body = hero(
        &icon("box", "big"),
        "This box is not ready",
        "It has started, and cannot show its pages yet. This page looks again by itself.",
    ) + &format!(
        r#"<p class="bad" role="alert">It waits for {}.</p><p class="hint">pipeOS {}</p>"#,
        esc(why),
        esc(&release::Version::built_as_text())
    ) + &which(serial);
    alone("This box is not ready", None, &body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_says_why_and_which_machine() {
        let page = page(
            "its certificates: the data volume is not mounted at /data",
            Some("MJ0<7"),
        );
        assert!(page.contains("It waits for its certificates: the data volume is not mounted at /data."));
        assert!(page.contains("serial number: MJ0&lt;7"));
        let short = String::from_utf8(short(Some("its keys: no")).body).unwrap();
        assert!(short.starts_with("not ready\nwaits for its keys: no\n"), "{short}");
    }
}
