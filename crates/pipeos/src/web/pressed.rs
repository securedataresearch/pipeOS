//! The pages for whoever looks after the box over ssh (#440): `pipeos show`
//! and `pipeos press` ask here, so that an assistant on another computer
//! does what a person does in a browser.
//!
//! The dashboard listens at a socket in a folder the box's start made for
//! the user `manage`, whom the Owner's ssh key logs in as. Whoever asks
//! here is taken for an Owner, and that is what turning ssh on gave the key.
//! What belongs to a person is left to the browser: claiming the box,
//! signing in, accounts, passwords and the recovery code.

use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use door::{Account, Role};

use super::http::{Answer, Asked};
use super::{Web, pages};

/// The name what is done here is written down under.
const WHO: &str = "the ssh key";

/// What is a person's, by how its path begins.
const A_PERSONS: [&str; 6] = ["/setup", "/sign-", "/recover", "/me", "/users", "/recovery-code"];

/// How long one question may take to arrive, and its answer to go.
const EACH: Duration = Duration::from_secs(30);

/// Where the dashboard listens, for a `pipeosd` that listens at `door`.
pub fn place(door: &Path) -> PathBuf {
    door.parent().unwrap_or(Path::new(".")).join("buttons/sock")
}

/// Answers on threads of its own. Where the box's start made no folder,
/// nothing listens: the pages work as they do.
pub(super) fn serve(web: Arc<Web>, door: &Path) {
    let at = place(door);
    if !at.parent().is_some_and(Path::is_dir) {
        return;
    }
    let listen = || {
        // left by a dashboard that was stopped
        let _ = fs::remove_file(&at);
        let listener = UnixListener::bind(&at)?;
        // the folder says who may come this far
        fs::set_permissions(&at, fs::Permissions::from_mode(0o666))?;
        Ok::<_, io::Error>(listener)
    };
    let listener = match listen() {
        Ok(listener) => listener,
        Err(why) => return eprintln!("pipeos: `pipeos press` will not be answered: {}: {why}", at.display()),
    };
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let web = web.clone();
            thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(EACH));
                let _ = stream.set_write_timeout(Some(EACH));
                let answer = match Asked::read(&mut stream) {
                    Ok(asked) => web.pressed(&asked),
                    Err(Some(status)) => pages::sorry(status, "That was not read."),
                    Err(None) => return,
                };
                let _ = answer.write(&mut stream);
            });
        }
    });
}

impl Web {
    fn pressed(&self, asked: &Asked) -> Answer {
        if !matches!(asked.method.as_str(), "GET" | "POST") {
            return pages::sorry(501, "This box does not do that.");
        }
        if A_PERSONS.iter().any(|begins| asked.path.starts_with(begins)) {
            return pages::sorry(
                403,
                "That is a person's to do, signed in, in a browser. It is not done over ssh.",
            );
        }
        let accounts = match self.accounts() {
            Ok(accounts) => accounts,
            Err(why) => return pages::not_now(&why),
        };
        if accounts.people.is_empty() {
            return pages::sorry(
                403,
                "Nobody has claimed this box. Its first Owner does that in a browser.",
            );
        }
        let who = Account {
            name: WHO.into(),
            role: Role::Owner,
            change: 0,
            from: None,
            copied_to: Vec::new(),
        };
        self.open_page(asked, Some(&who), &accounts)
    }
}
