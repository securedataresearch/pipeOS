//! What one box may ask another (`docs/cluster.md` section 6), and how it is
//! sent: one line of JSON for a question, one for its answer, over a
//! [`Link`]. The list is [`Ask`]. It is fixed when pipeOS is built, and a box
//! refuses whatever is not on it.

use std::io::{self, Read, Write};
use std::time::Instant;

use super::sieve::{Found, Piece};
use crate::work::{Named, Work};
use cluster::{Members, Said};
use crypto::tls::{KnownBy, Link};
use crypto::{password, sha256};
use door::{AccountCopy, Person, Power, Secret, SharedAuthority};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// What a box answers to a question it does not know.
pub const NOT_ON_THE_LIST: &str = "that is not something one box may ask another";

/// The longest line: a full member list is a tenth of it.
const LONGEST: usize = 256 * 1024;

/// Everything one box may ask another.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Ask {
    /// I am here, and this is how I am. And you? From a member.
    Here(Here),
    /// The authority for `pipeos.local`. From a member.
    Authority {},
    /// Your jobs, what waits for review, and your notices: names and times.
    /// For the jobs a box is remembered by while it is down, and from a box
    /// on the version before, whose cluster page asks it. From a member.
    Work {},
    /// The same, as much as this person's role on your box lets them see, for
    /// the cluster page. From a member, which is believed about who is signed
    /// in on it.
    WorkFor(Person),
    /// The names and sizes of your files, if this person's role on your box
    /// opens them. There is no question that gets what is in one. From a
    /// member.
    FilesFor(Person),
    /// Who your Owners are, so that only they are told of your jobs while you
    /// are down. From a member.
    Owners {},
    /// When did you last hear the box with this id? For the page that brings
    /// a box back from a backup, which says what is lost. From a member.
    LastHeard { id: String },
    /// I am taking the place of the box `id`, which is dead. Which accounts
    /// did you copy to it? Hand them to me as they are now, and count me as
    /// having them. With `only_look`, nothing is handed over: would you?
    /// From a member.
    InPlaceOf { id: String, only_look: bool },
    /// Sieve this piece, and say what is in it: how many primes, the first
    /// and the last, and the largest gaps. From a member.
    Count(Piece),
    /// An Owner here copies this account to you. From a member.
    TakeAccount(AccountCopy),
    /// An Owner here takes away the account that was copied to you. From a
    /// member.
    DropAccount { name: String },
    /// An Owner here typed in a key for every box, or with none has it
    /// forgotten on every box. From a member.
    TakeKey { name: String, value: Option<Secret> },
    /// What did you give the box `id`, which was taken out? Names of
    /// accounts and of keys, never a password or a key. From a member.
    Given { id: String },
    /// An Owner here updates every box: install the newest version you are
    /// offered, as your own button does. Asked again, a box that could not
    /// says why. From a member.
    Update {},
    /// An Owner here goes back on every box: which version would you go back
    /// to, and what would be lost? From a member.
    BackPlan {},
    /// And go back to that one, as your own button does. Refused if it is
    /// not the one you would go back to; asked again, a box that could not
    /// says why. From a member.
    Back { version: String },
    /// An Owner here shuts you down or restarts you, as your own button
    /// does. A box that cannot says why. From a member.
    Power { how: Power },
    /// Are you updating, and are you healthy, now? A box asks before it
    /// updates itself (#432). From a member.
    Updating {},
    /// I am about to restart, and let `pipeos.local` go if I have it: do not
    /// wait for me to fall silent. `updating` says that it is for another
    /// version. From a member.
    Leaving { updating: bool },
    /// Let us work out six digits: this is the digest of my number. To a box
    /// that waits.
    Compare { commitment: String },
    /// And this is my number. To a box that waits.
    Reveal { number: String },
    /// An Owner accepted you. To a box that waits, from one it worked out
    /// digits with.
    Join {
        members: Members,
        authority: SharedAuthority,
    },
    /// This box's pass let you in (#746): here is the list, with you in it
    /// as a machine that only works. To a machine that waits and showed a
    /// pass, from the box it worked out digits with.
    JoinToWork { members: Members },
}

/// What the other box answers.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub enum Told {
    Here(Here),
    Authority(SharedAuthority),
    Work(Work),
    Files {
        files: Vec<Named>,
    },
    Owners {
        people: Vec<Person>,
    },
    /// The names of what a box was given.
    Given {
        accounts: Vec<String>,
        keys: Vec<String>,
    },
    /// In seconds since 1970, if it ever was.
    LastHeard {
        at: Option<u64>,
    },
    /// The accounts a box had copied to the one whose place is taken.
    Copies {
        accounts: Vec<AccountCopy>,
    },
    /// The person asked for has no account here.
    NoAccount {},
    /// Their role here does not open that.
    Closed {},
    /// Not finished yet, said every second.
    StillCounting {},
    /// What a sieve of the piece found.
    Counted(Found),
    /// It counts something else now.
    Busy {},
    /// My own number, said before I know yours; and what I am.
    Number {
        number: String,
        model: String,
        /// A machine with no disk (#715). Left out by a box that has one,
        /// so that a box on the version before reads what it says.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        no_disk: bool,
        /// What it shows for the pass it was started with (#746), for this
        /// connection. Left out by a machine that has none, as above.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        proof: Option<String>,
    },
    /// Both numbers are known.
    Compared {},
    Joined {},
    /// The version a box would go back to, and the parts of what it saved
    /// that would be as they were before the update.
    BackPlan {
        version: String,
        lost: Vec<String>,
    },
    /// The answer to whether a box is updating, and its last health verdict.
    Updating {
        updating: bool,
        well: Option<bool>,
    },
    /// The account was taken, or taken away.
    Done {},
    /// Not done, and why.
    No {
        why: String,
    },
}

/// What a member says about itself every few seconds.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Here {
    /// Whether it has the name `pipeos.local` (the `cluster` crate).
    pub said: Said,
    pub members: Members,
    /// Which authority it has.
    pub authority: String,
    pub version: String,
    /// Its last health verdict, if it has had one.
    pub well: Option<bool>,
}

/// A link, and what has come over it that nobody read yet.
#[derive(Debug)]
pub struct Talk {
    pub link: Link,
    held: Vec<u8>,
}

impl Talk {
    pub fn over(link: Link) -> Self {
        Talk { link, held: Vec::new() }
    }

    /// The next line. One that is not on the list is an error of the kind
    /// `InvalidData`.
    pub fn hear<T: DeserializeOwned>(&mut self) -> io::Result<T> {
        self.hear_at_most(LONGEST)
    }

    /// The same, for a line of at most `longest` bytes.
    pub fn hear_at_most<T: DeserializeOwned>(&mut self, longest: usize) -> io::Result<T> {
        // only what is new is looked through
        let mut looked = 0;
        let end = loop {
            if let Some(end) = self.held[looked..].iter().position(|byte| *byte == b'\n') {
                break looked + end;
            }
            looked = self.held.len();
            if self.held.len() > longest {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let mut piece = [0; 16 * 1024];
            let length = self.link.read(&mut piece)?;
            if length == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            self.held.extend(&piece[..length]);
        };
        if end > longest {
            return Err(io::ErrorKind::InvalidData.into());
        }
        let line: Vec<u8> = self.held.drain(..=end).collect();
        serde_json::from_slice(&line).map_err(|_| io::ErrorKind::InvalidData.into())
    }

    pub fn say(&mut self, what: &impl Serialize) -> io::Result<()> {
        let mut line = serde_json::to_vec(what)?;
        line.push(b'\n');
        self.link.write_all(&line)?;
        self.link.flush()
    }

    /// Asks, and waits for the answer. A no is an error with its reason.
    pub fn ask(&mut self, what: &Ask) -> Result<Told, String> {
        self.link.set_until(Instant::now() + super::TO_ANSWER);
        self.say(what).map_err(|e| e.to_string())?;
        match self.hear().map_err(|e| e.to_string())? {
            Told::No { why } => Err(why),
            told => Ok(told),
        }
    }
}

/// The digest of a number, said before the number itself, so that whoever
/// said it cannot choose another once it has seen the other box's.
pub fn commitment(number: &str) -> String {
    password::hex(&sha256(&[b"pipeos-digits-commitment", number.as_bytes()].concat()))
}

/// The six digits that both boxes show. They are made from the connection,
/// both boxes' keys and a number from each: somebody between the two boxes
/// has two connections, and gets the same digits on both only by luck, one
/// time in a million.
pub fn digits(tied: &[u8; 32], opened: &KnownBy, accepted: &KnownBy, numbers: (&str, &str)) -> u32 {
    let digest = sha256(
        &[
            b"pipeos-digits",
            &tied[..],
            &opened.ed25519,
            &opened.ml_dsa_87,
            &accepted.ed25519,
            &accepted.ml_dsa_87,
            &sha256(numbers.0.as_bytes()),
            &sha256(numbers.1.as_bytes()),
        ]
        .concat(),
    );
    let mut eight = [0; 8];
    eight.copy_from_slice(&digest[..8]);
    // below a million, so it fits
    u32::try_from(u64::from_be_bytes(eight) % 1_000_000).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_on_the_list_is_not_a_question() {
        for line in [
            r#"{"run":{"command":"id"}}"#,
            r#"{"authority":{"of":"another"}}"#,
            r#"{"file":{"name":"rota.txt"}}"#,
            r#"{"files":{"name":"rota.txt"}}"#,
            r#""here""#,
            "",
        ] {
            assert!(serde_json::from_str::<Ask>(line).is_err(), "{line}");
        }
        assert!(serde_json::from_str::<Ask>(r#"{"authority":{}}"#).is_ok());
    }

    #[test]
    fn the_digits_are_of_one_connection_and_of_both_numbers() {
        let who = |byte| KnownBy {
            ed25519: [byte; 32],
            ml_dsa_87: [byte; 32],
        };
        let one = digits(&[1; 32], &who(1), &who(2), ("a", "b"));
        assert!(one < 1_000_000);
        for other in [
            digits(&[2; 32], &who(1), &who(2), ("a", "b")),
            digits(&[1; 32], &who(3), &who(2), ("a", "b")),
            digits(&[1; 32], &who(1), &who(2), ("a", "c")),
            digits(&[1; 32], &who(1), &who(2), ("c", "b")),
        ] {
            assert_ne!(one, other);
        }
    }
}
