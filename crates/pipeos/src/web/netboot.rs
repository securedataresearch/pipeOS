//! What a machine with no disk fetches from this box before it starts
//! (#715, docs/boot-and-update.md section 15): the system image this box
//! runs, and its signature file. They are handed out on port 80, with no
//! encryption and to whoever asks, as a release is: the image is public, and
//! the machine checks it against the release keys before it starts it.
//!
//! Only while an Owner has "Let machines start from this box" on. The
//! service `pipeos-netboot` in the image then puts the two here, the image
//! as a device that can only be read with its length beside it; with the
//! switch off there is nothing here and the answer is that there is not.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

/// Where the service puts them.
pub(super) const FILES: &str = "/run/pipeos/netboot";

/// How long one machine has to fetch the image, and how many fetch at once.
pub(super) const TO_FETCH: Duration = Duration::from_secs(600);
const AT_ONCE: usize = 4;

const IMAGE: &str = "pipeos.squashfs";
const SIGNATURE: &str = "pipeos.squashfs.sig";

/// Whether this path is one a machine with no disk asks for.
pub(super) fn is_asked(path: &str) -> bool {
    path.strip_prefix("/start/")
        .is_some_and(|name| name == IMAGE || name == SIGNATURE)
}

/// Sends the file this path names from `files`, or says that it is not
/// there, or that the box is handing out as many as it does at once.
pub(super) fn hand_out(files: &Path, path: &str, to: &mut impl Write) -> io::Result<()> {
    static NOW: AtomicUsize = AtomicUsize::new(0);
    let name = path.strip_prefix("/start/").unwrap_or_default();
    let Some((mut file, length)) = open(files, name) else {
        return to.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    };
    if NOW.fetch_add(1, Ordering::SeqCst) >= AT_ONCE {
        NOW.fetch_sub(1, Ordering::SeqCst);
        return to.write_all(
            b"HTTP/1.1 503 Service Unavailable\r\nRetry-After: 10\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        );
    }
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n"
    );
    let sent = to
        .write_all(head.as_bytes())
        .and_then(|()| io::copy(&mut (&mut file).take(length), to))
        .and_then(|_| to.flush());
    NOW.fetch_sub(1, Ordering::SeqCst);
    sent
}

/// The file and how much of it is sent: all of the signature file, and of
/// the image what the service says, since a slot is longer than its image.
fn open(files: &Path, name: &str) -> Option<(File, u64)> {
    let file = File::open(files.join(name)).ok()?;
    let length = match name {
        IMAGE => fs::read_to_string(files.join("size")).ok()?.trim().parse().ok()?,
        SIGNATURE => file.metadata().ok()?.len(),
        _ => return None,
    };
    Some((file, length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_image_is_sent_as_long_as_it_is_said_to_be_and_nothing_else_is_sent() {
        let files = std::env::temp_dir().join(format!("pipeos-netboot-{}", std::process::id()));
        fs::create_dir_all(&files).unwrap();
        let sent = |path: &str| {
            let mut to = Vec::new();
            hand_out(&files, path, &mut to).unwrap();
            String::from_utf8(to).unwrap()
        };
        // switched off: nothing is there
        assert!(sent("/start/pipeos.squashfs").starts_with("HTTP/1.1 404 "));
        fs::write(files.join(IMAGE), "the image, and what follows it in its slot").unwrap();
        fs::write(files.join("size"), "9\n").unwrap();
        fs::write(files.join(SIGNATURE), "signed\n").unwrap();
        assert!(sent("/start/pipeos.squashfs").ends_with("Content-Length: 9\r\nConnection: close\r\n\r\nthe image"));
        assert!(sent("/start/pipeos.squashfs.sig").ends_with("\r\n\r\nsigned\n"));
        // no other file of the folder, and none outside it
        assert!(is_asked("/start/pipeos.squashfs") && !is_asked("/start/size") && !is_asked("/start/../x"));
        assert!(sent("/start/size").starts_with("HTTP/1.1 404 "));
        fs::remove_dir_all(&files).unwrap();
    }
}
