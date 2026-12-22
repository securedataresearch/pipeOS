//! What the box says on its own screen about serving its pages (#404).
//!
//! The dashboard may not open the console, and it is the one that waits:
//! so `pipeosd` says it, where it gives the dashboard its certificates or
//! refuses them. Each thing is said once, not once a second.

use std::io::Write as _;
use std::sync::{Mutex, PoisonError};

static SAID: Mutex<String> = Mutex::new(String::new());

/// The line for what became of the dashboard's asking.
pub fn line(refused: Option<&str>) -> String {
    match refused {
        None => "pipeos: this box is ready. In a browser on this network: https://pipeos.local".into(),
        Some(why) => format!("pipeos: this box is not ready, and shows no pages: {why}"),
    }
}

/// Writes the line to the screen, unless it is what was said last. Where
/// there is no console to open, as in a check, nothing is said.
pub fn say(refused: Option<&str>) {
    let now = line(refused);
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if *said == now {
        return;
    }
    if let Ok(mut console) = std::fs::OpenOptions::new().write(true).open("/dev/console") {
        let _ = writeln!(console, "{now}");
    }
    *said = now;
}
