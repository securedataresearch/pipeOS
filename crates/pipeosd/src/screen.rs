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

/// The line of a box without its data volume (#439). It gives the box's
/// address: in an office with other boxes, `pipeos.local` is one of those.
fn shut_line(state: door::VolumeState, address: Option<&str>) -> String {
    let what = match state {
        door::VolumeState::NoChip => "this box cannot start: its security chip is off",
        _ => "this box is locked, and opens with its recovery code",
    };
    match address {
        Some(address) => format!("pipeos: {what}. In a browser on this network: https://{address}"),
        None => format!("pipeos: {what}. It has no network yet: plug in its cable"),
    }
}

/// The box's own address, from what `ip -4 -o addr` prints.
fn address_in(text: &str) -> Option<&str> {
    let mut addresses = text
        .lines()
        .filter_map(|line| line.split_once(" inet ")?.1.split('/').next());
    addresses.find(|address| !address.starts_with("127."))
}

/// Says it, and again when the address changes, until the box restarts:
/// which is how a box without its volume gets it.
pub fn keep_saying_shut(state: door::VolumeState) -> ! {
    loop {
        let printed = std::process::Command::new("ip")
            .args(["-4", "-o", "addr", "show", "up"])
            .output();
        let printed = printed.map_or_else(|_| String::new(), |out| String::from_utf8_lossy(&out.stdout).into());
        say_line(shut_line(state, address_in(&printed)));
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

/// Says what became of the dashboard's asking.
pub fn say(refused: Option<&str>) {
    say_line(line(refused));
}

/// Writes the line to the screen, unless it is what was said last. Where
/// there is no console to open, as in a check, nothing is said.
fn say_line(now: String) {
    let mut said = SAID.lock().unwrap_or_else(PoisonError::into_inner);
    if *said == now {
        return;
    }
    if let Ok(mut console) = std::fs::OpenOptions::new().write(true).open("/dev/console") {
        // in one piece, or what another program says comes between the line
        // and its end
        let _ = console.write_all(format!("{now}\n").as_bytes());
    }
    *said = now;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A locked box among others is found by its address, and by nothing else.
    #[test]
    fn a_locked_box_says_its_own_address() {
        let printed = "1: lo    inet 127.0.0.1/8 scope host lo\\  valid_lft forever\n\
                       2: eth0    inet 192.168.1.80/24 brd 192.168.1.255 scope global eth0\\  valid_lft 60sec\n";
        let line = shut_line(door::VolumeState::Locked, address_in(printed));
        assert!(line.ends_with("https://192.168.1.80"), "{line}");
        assert_eq!(address_in(""), None);
    }
}
