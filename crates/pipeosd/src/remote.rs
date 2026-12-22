//! Managing this box from another computer, over ssh (#440).
//!
//! Off until an Owner turns it on with one public key. Whoever holds the
//! other half of that key logs in as the user `manage`, who is not root and
//! may ask `pipeosd` what the command line asks (`main.rs`). What is kept
//! here is the key; the service `pipeos-remote` in the image reads it at
//! each start, makes the box's own ssh key once, and opens the port only
//! while it runs.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The service in the image, and the longest key taken.
const SERVICE: &str = "pipeos-remote";
const LONGEST: usize = 8192;

/// The kinds of key OpenSSH takes for a login.
const KINDS: [&str; 7] = [
    "ssh-ed25519",
    "sk-ssh-ed25519@openssh.com",
    "ecdsa-sha2-nistp256",
    "ecdsa-sha2-nistp384",
    "ecdsa-sha2-nistp521",
    "sk-ecdsa-sha2-nistp256@openssh.com",
    "ssh-rsa",
];

fn file(state_dir: &Path) -> PathBuf {
    state_dir.join("remote").join("key")
}

/// The key that may log in, or `None` if ssh is off.
pub fn key(state_dir: &Path) -> Option<String> {
    let kept = fs::read_to_string(file(state_dir)).ok()?;
    one_key(&kept).ok()
}

/// One public key as OpenSSH writes it: its kind, the key, and perhaps a
/// name for it. A line that begins with anything else could carry options
/// that change what the login may do, and is refused.
pub fn one_key(text: &str) -> Result<String, String> {
    let text = text.trim();
    if text.len() > LONGEST || text.contains(['\n', '\r']) {
        return Err("that is not one public key: it is one line, such as the file id_ed25519.pub holds".into());
    }
    let mut words = text.split_ascii_whitespace();
    let (kind, key) = (words.next().unwrap_or_default(), words.next().unwrap_or_default());
    let name: Vec<&str> = words.collect();
    let plain = |word: &str| {
        word.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"@._-+=/".contains(&b))
    };
    if !KINDS.contains(&kind) {
        return Err(format!(
            "that is not a public key ssh takes: it begins with its kind, such as ssh-ed25519, not with '{}'",
            kind.chars().take(24).collect::<String>()
        ));
    }
    if key.len() < 40 || !key.bytes().all(|b| b.is_ascii_alphanumeric() || b"+/=".contains(&b)) {
        return Err("that public key is not whole".into());
    }
    if !name.iter().all(|word| plain(word)) {
        return Err("the name after the key may have letters, numbers and @ . _ - only".into());
    }
    Ok(std::iter::once(kind)
        .chain([key])
        .chain(name)
        .collect::<Vec<_>>()
        .join(" "))
}

/// Turns ssh on for `new`, or off, and says what holds after.
pub fn set(state_dir: &Path, new: Option<&str>) -> Result<Option<String>, String> {
    let file = file(state_dir);
    let new = new.map(one_key).transpose()?;
    match &new {
        Some(key) => {
            let folder = file.parent().ok_or("the saved state has no place for it")?;
            let said = |e: std::io::Error| format!("the key was not kept: {e}");
            fs::create_dir_all(folder).map_err(said)?;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).map_err(said)?;
            fs::write(&file, format!("{key}\n")).map_err(said)?;
        }
        None => match fs::remove_file(&file) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("the key was not removed: {e}")),
        },
    }
    // the service reads the key again: there with it, gone without it
    let ran = Command::new("rc-service")
        .args([SERVICE, "restart"])
        .stdin(Stdio::null())
        .output();
    match ran {
        Ok(said) if said.status.success() => {}
        Ok(said) => {
            let why = String::from_utf8_lossy(&said.stderr);
            return Err(format!(
                "the key is kept, and ssh was not started again: {}",
                why.lines().last().unwrap_or("the service failed").trim()
            ));
        }
        Err(e) => return Err(format!("the key is kept, and ssh was not started again: {e}")),
    }
    eprintln!(
        "pipeosd: managing this box over ssh is {}",
        if new.is_some() { "on, for one key" } else { "off" }
    );
    Ok(new)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_public_key_is_taken_and_a_line_with_options_is_not() {
        let key = "AAAAC3NzaC1lZDI1NTE5AAAAIBvV6wZ5dYQ3mX7QkqkqkqkqkqkqkqkqkqkqkqkqkqkQ";
        assert_eq!(
            one_key(&format!("  ssh-ed25519 {key}  sam@desk \n")).unwrap(),
            format!("ssh-ed25519 {key} sam@desk")
        );
        for bad in [
            format!("command=\"sh\" ssh-ed25519 {key}"),
            format!("ssh-ed25519 {key}\nssh-ed25519 {key}"),
            "ssh-ed25519 AAAA".into(),
            format!("ssh-ed25519 {key} a\"b"),
            String::new(),
        ] {
            assert!(one_key(&bad).is_err(), "{bad}");
        }
    }
}
