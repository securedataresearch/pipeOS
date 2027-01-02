//! This box's part in its cluster (`docs/cluster.md`): finding other boxes,
//! accepting new ones, keeping the member list the same on all of them, and
//! deciding which of them answers for `pipeos.local`.
//!
//! It runs inside the dashboard, without privilege. The list and the keys
//! are kept by `pipeosd`, which checks every change.

mod around;
mod count;
mod limit;
mod sieve;
mod talk;

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use cluster::{Authority, EVERY, Member, Members, Name, QUIET};
use crypto::password;
use crypto::tls::{Identity, KnownBy, Link, Timed};
use door::{Account, AccountCopy, Copied, HeardJobs, Person, Power, Request, Response, Role, TakenOut, Verdict};

use crate::announce;
use crate::asks::{Asks, NOT_AN_ANSWER};
use crate::work::{self, Named, Work};
use around::{Around, Word};
pub use count::{Measured, SHORT, STANDARD, Share};
pub use limit::Limit;
use talk::{Ask, Here, Talk, Told};

/// Where boxes speak to each other, TCP and UDP.
const PORT: u16 = 7473;

/// How long opening a link may take, and one answer over it.
const TO_CONNECT: Duration = Duration::from_secs(2);
const TO_ANSWER: Duration = Duration::from_secs(8);

/// How long six digits are good for, on both boxes.
const DIGITS_LAST: Duration = Duration::from_secs(10 * 60);

/// The most boxes listed as waiting, and the most that may have worked out
/// digits with a box that waits.
const MOST_WAITING: usize = 16;

/// Links from one address in a minute when it is not a member's; all that are
/// served at once; those of them that are kept for members; and one
/// address's.
const STRANGER_LINKS: u32 = 30;
const LINKS: usize = 32;
const FOR_MEMBERS: usize = 12;
const LINKS_EACH: usize = 6;

/// How much a box that is not a member may send in one line, and how many
/// questions it may put on one link: a box that waits is asked two things and
/// then told one, and one that was taken out says one.
const LONGEST_FROM_A_STRANGER: usize = 128 * 1024;
const STRANGER_QUESTIONS: usize = 4;

/// How often a box begins to work out digits while they last, and how often
/// with one address. Either end can know the digits before the other, and
/// could begin again until they are the ones it wants (`docs/cluster.md`
/// section 5 has the odds).
const COMPARES: usize = 32;
const COMPARES_EACH: usize = 4;

/// The most boxes that may have worked out digits with one that waits: two
/// clusters of four.
const MOST_ASKERS: usize = 8;

/// How long a box that waits listens before it answers for `pipeos.local`.
const LISTEN_FIRST: Duration = Duration::from_secs(5);

/// How often each other box is asked for its jobs, so that they can still be
/// said when it is down.
const JOBS_EVERY: Duration = Duration::from_secs(60);

/// The most jobs of one box that are kept.
const MOST_JOBS: usize = 100;

/// How often the box looks at its own health for the others to see.
const HEALTH_EVERY: Duration = Duration::from_secs(60);

/// The longest a restart waits for the others to hear of it.
const TO_LEAVE: Duration = Duration::from_secs(3);

/// What a box that said it was restarting still has on its way is not
/// listened to for this long.
const STILL_SPEAKS: Duration = Duration::from_secs(5);

/// How long a box that restarts for another version is waited for while it
/// is away. One that is not back by then is taken to be switched off.
const AWAY_FOR_AN_UPDATE: Duration = Duration::from_secs(15 * 60);

pub fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A new box that an Owner may accept.
#[derive(Debug, Clone)]
pub struct Waiting {
    pub id: String,
    pub model: String,
    /// It was started over the network and keeps nothing.
    pub no_disk: bool,
    pub digits: u32,
    /// What it showed for a pass, if it was started with one (#746).
    shown: Option<door::PassShown>,
    at: Ipv4Addr,
    known_by: KnownBy,
    began: Instant,
    seen: Instant,
}

/// What one box shows a person.
#[derive(Debug, Clone)]
pub enum Theirs<T> {
    Shown(T),
    /// They have no account there.
    NoAccount,
    /// Their role there does not open it.
    Closed,
    /// It did not say: it does not answer, or runs a version that does not
    /// know the question.
    Silent,
}

/// What a page says about a box in the cluster.
#[derive(Debug, Clone)]
pub struct Shown {
    pub id: String,
    pub name: String,
    pub is_this: bool,
    pub up: bool,
    /// When it was last heard, in seconds since 1970, if it ever was.
    pub seen: Option<u64>,
    pub has_name: bool,
    pub version: String,
    pub well: Option<bool>,
    /// What it does in the team, if it was given a role.
    pub role: Option<cluster::Role>,
    /// A machine with no disk: its record is one that ends (#715).
    pub no_disk: bool,
    /// A program on a computer that is not a box: it holds the cluster
    /// and does none of its work (#715).
    pub no_work: bool,
    /// It came in by a pass: it only works, and leaves at this time, in
    /// seconds since 1970 (#746).
    pub works_until: Option<u64>,
}

#[derive(Debug)]
struct Peer {
    at: Ipv4Addr,
    heard: Instant,
    has_name: bool,
    version: String,
    well: Option<bool>,
}

#[derive(Debug)]
struct State {
    /// Nothing is said or answered before `pipeosd` was asked once.
    known: bool,
    claimed: bool,
    /// Whether it is without its data volume (#439).
    shut: bool,
    box_name: Option<String>,
    members: Members,
    authority: String,
    name: Name,
    has_name: bool,
    /// What this box last said about the name.
    said: cluster::Said,
    peers: BTreeMap<String, Peer>,
    waiting: BTreeMap<String, Waiting>,
    /// The boxes that worked out digits with this one while it waits.
    askers: Vec<Asker>,
    /// Each time digits were begun, and for which address.
    compares: Vec<(Ipv4Addr, Instant)>,
    well: Option<bool>,
    /// When other members were last heard, as `pipeosd` keeps it.
    seen: BTreeMap<String, u64>,
    /// Whether it was asked for that yet.
    seen_read: bool,
    /// The jobs each other member last said it has, kept as `seen` is.
    jobs: BTreeMap<String, HeardJobs>,
    /// When each was last asked for them.
    jobs_asked: BTreeMap<String, Instant>,
    /// The boxes that said they were restarting.
    left: BTreeMap<String, Left>,
}

#[derive(Debug)]
struct Left {
    at: Instant,
    /// For another version.
    updating: bool,
}

#[derive(Debug)]
struct Asker {
    at: Ipv4Addr,
    known_by: KnownBy,
    digits: u32,
    when: Instant,
}

/// What became of another box's asking this one to update.
#[derive(Debug, Default)]
enum Asked {
    #[default]
    No,
    /// Asked, and the pages have not begun yet.
    Waits,
    Begun,
    /// Why not, until the box that asked has heard it.
    Failed(String),
}

/// What going back would do on a box: the version and the parts of what it
/// saved that would be lost, or why it cannot be said or done.
pub type BackPlan = Result<(String, Vec<String>), String>;

/// What became of another box's asking this one to go back.
#[derive(Debug, Default)]
enum Back {
    #[default]
    Not,
    /// Under way: the box restarts.
    Going,
    /// Why not, until the box that asked has heard it.
    Failed(String),
}

/// This box among the others.
#[derive(Debug)]
pub struct Boxes {
    /// Whether a box of the cluster asked this one to update.
    update: Mutex<Asked>,
    /// Whether a box of the cluster asked this one to go back.
    back: Mutex<Back>,
    /// Whether this box is on its way to another version.
    updating: AtomicBool,
    /// Whether it is about to stop, and has let the others know.
    leaving: AtomicBool,
    door: Asks,
    me: Identity,
    id: String,
    began: Instant,
    around: Around,
    state: Mutex<State>,
    links: Mutex<(Limit, BTreeMap<Ipv4Addr, usize>)>,
    /// Held while the list is asked for or changed, until the answer is taken
    /// in, so that an older answer never replaces a newer one.
    asking: Mutex<()>,
    model: OnceLock<String>,
    counts: Mutex<Counts>,
    /// Whether this box counts a piece now.
    is_counting: Arc<AtomicBool>,
    /// Whether a piece of its own waits for that.
    own_waits: AtomicBool,
    /// The small primes, worked out once for every piece.
    small: Arc<Mutex<sieve::Small>>,
}

/// The counts of primes this box gave out (#549).
#[derive(Debug, Default)]
struct Counts {
    number: u64,
    now: Option<count::Counting>,
    before: Vec<count::Measured>,
}

impl Boxes {
    /// Starts finding and answering other boxes, on threads of its own.
    /// While `pipeosd` does not give this box's keys, `waits` is told why.
    pub fn start(door: Asks, waits: impl Fn(&str)) -> io::Result<Arc<Self>> {
        let (listener, around) = (TcpListener::bind((Ipv4Addr::UNSPECIFIED, PORT))?, Around::new()?);
        let me = loop {
            match identity(&door) {
                Ok(me) => break me,
                Err(why) => {
                    waits(&why);
                    thread::sleep(Duration::from_secs(3));
                }
            }
        };
        let id = me.known_by().id();
        let boxes = Arc::new(Boxes {
            update: Mutex::default(),
            back: Mutex::default(),
            updating: AtomicBool::default(),
            leaving: AtomicBool::default(),
            door,
            id: id.clone(),
            me,
            began: Instant::now(),
            around,
            state: Mutex::new(State {
                known: false,
                claimed: false,
                shut: false,
                box_name: None,
                members: Members::default(),
                authority: String::new(),
                name: Name::new(&id, Duration::ZERO),
                has_name: false,
                said: None,
                peers: BTreeMap::new(),
                waiting: BTreeMap::new(),
                askers: Vec::new(),
                compares: Vec::new(),
                well: None,
                seen: BTreeMap::new(),
                seen_read: false,
                jobs: BTreeMap::new(),
                jobs_asked: BTreeMap::new(),
                left: BTreeMap::new(),
            }),
            links: Mutex::new((Limit::new(STRANGER_LINKS), BTreeMap::new())),
            asking: Mutex::default(),
            model: OnceLock::new(),
            counts: Mutex::default(),
            is_counting: Arc::default(),
            own_waits: AtomicBool::default(),
            small: Arc::default(),
        });
        let run = |work: fn(&Arc<Boxes>)| {
            let boxes = boxes.clone();
            thread::spawn(move || work(&boxes));
        };
        run(|boxes| {
            boxes.around.listen(|| boxes.word(), |ip| boxes.is_at_a_member(ip));
        });
        run(|boxes| {
            loop {
                boxes.tick();
                thread::sleep(EVERY);
            }
        });
        run(|boxes| {
            loop {
                let limit = door::HEALTH_LIMIT + door::TIMEOUT;
                let verdict = boxes.door.ask_within(&Request::Health {}, limit);
                held(&boxes.state).well = match verdict {
                    Ok(Response::Health { verdict }) => Some(verdict == Verdict::Pass {}),
                    _ => None,
                };
                thread::sleep(HEALTH_EVERY);
            }
        });
        run(|boxes| {
            while let Err(e) = announce::serve(|| boxes.names()) {
                eprintln!("pipeos: the name cannot be answered for: {e}");
                thread::sleep(Duration::from_secs(5));
            }
        });
        let answers = boxes.clone();
        thread::spawn(move || answers.listen(&listener));
        Ok(boxes)
    }

    // ---- what the pages ask

    /// Whether there are others in this box's cluster.
    pub fn in_a_cluster(&self) -> bool {
        held(&self.state).members.now().len() > 1
    }

    /// Changes when the certificates have to be read again.
    pub fn names_and_authority(&self) -> (Option<String>, String) {
        let state = held(&self.state);
        (state.box_name.clone(), state.authority.clone())
    }

    /// What this box calls itself at pipe ([`crate::pipe_key::machine`]).
    pub fn name_at_pipe(&self) -> String {
        let members = self.members();
        let mine = members.iter().find(|member| member.is_this);
        let others: Vec<String> = members
            .iter()
            .filter(|member| !member.is_this)
            .map(|member| member.name.clone())
            .collect();
        crate::pipe_key::machine(mine.map_or("", |member| member.name.as_str()), &self.id, &others)
    }

    /// The boxes in the cluster, in their order.
    pub fn members(&self) -> Vec<Shown> {
        let state = held(&self.state);
        let show = |(id, member): (&str, &Member)| {
            let is_this = id == self.id;
            let peer = state.peers.get(id);
            let up = is_this || peer.is_some_and(|peer| peer.heard.elapsed() < QUIET);
            Shown {
                id: id.into(),
                name: member.name.clone(),
                is_this,
                up,
                seen: peer
                    .map(|peer| now().saturating_sub(peer.heard.elapsed().as_secs()))
                    .or_else(|| state.seen.get(id).copied()),
                has_name: if is_this {
                    state.has_name
                } else {
                    up && peer.is_some_and(|peer| peer.has_name)
                },
                version: if is_this {
                    release::Version::built_as_text()
                } else {
                    peer.map(|peer| peer.version.clone()).unwrap_or_default()
                },
                well: if is_this {
                    state.well
                } else {
                    peer.and_then(|peer| peer.well)
                },
                role: member.role,
                no_disk: member.ends.is_some(),
                no_work: member.no_work,
                works_until: member.works_until,
            }
        };
        state.members.now().into_iter().map(show).collect()
    }

    /// Who has this account on this box, as the other boxes know them.
    pub fn person(&self, account: &Account) -> Person {
        work::person(account, &self.id)
    }

    /// The jobs, reviews and notices of each box, as much of them as this
    /// person's role there lets them see.
    pub fn work(&self, who: &Account) -> Vec<(Shown, Theirs<Work>)> {
        let person = self.person(who);
        self.of_each(self.members(), |one, at| {
            if one.is_this {
                return work::of(&self.door).map_or(Theirs::Silent, |work| Theirs::Shown(work.for_role(who.role)));
            }
            match self.ask_box(&one.id, at, &Ask::WorkFor(person.clone())) {
                Some(Told::Work(work)) => Theirs::Shown(work),
                Some(Told::NoAccount {}) => Theirs::NoAccount,
                _ => Theirs::Silent,
            }
        })
    }

    /// The names and sizes of the files of each other box, for whoever's role
    /// there opens them.
    pub fn files_elsewhere(&self, who: &Account) -> Vec<(Shown, Theirs<Vec<Named>>)> {
        let person = self.person(who);
        let others = self.members().into_iter().filter(|one| !one.is_this).collect();
        self.of_each(others, |one, at| {
            match self.ask_box(&one.id, at, &Ask::FilesFor(person.clone())) {
                Some(Told::Files { files }) => Theirs::Shown(files),
                Some(Told::NoAccount {}) => Theirs::NoAccount,
                Some(Told::Closed {}) => Theirs::Closed,
                _ => Theirs::Silent,
            }
        })
    }

    /// Does the same for each of these boxes, all at once, with where it is
    /// if it answers.
    fn of_each<T: Send>(
        &self,
        boxes: Vec<Shown>,
        of: impl Fn(&Shown, Option<Ipv4Addr>) -> T + Sync,
    ) -> Vec<(Shown, T)> {
        let at: BTreeMap<String, Ipv4Addr> = self
            .others()
            .into_iter()
            .filter_map(|(id, _, at)| Some((id, at?)))
            .collect();
        let (at, of) = (&at, &of);
        thread::scope(|scope| {
            let asked: Vec<_> = boxes
                .into_iter()
                .map(|one| scope.spawn(move || (of(&one, at.get(&one.id).copied()), one)))
                .collect();
            asked
                .into_iter()
                .filter_map(|asked| asked.join().ok())
                .map(|(said, one)| (one, said))
                .collect()
        })
    }

    /// One question to another member, if it answers.
    fn ask_box(&self, id: &str, at: Option<Ipv4Addr>, ask: &Ask) -> Option<Told> {
        let known = |who: &KnownBy| who.id() == id;
        self.open(at?, known).ok()?.ask(ask).ok()
    }

    /// Asks another box for its jobs and who may be told of them, and keeps
    /// both for while it is down.
    fn keep_jobs(&self, id: &str, at: Ipv4Addr) -> Result<(), String> {
        let known = |who: &KnownBy| who.id() == id;
        let mut talk = self.open(at, known)?;
        let Told::Work(work) = talk.ask(&Ask::Work {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        // a box that does not know the question has nobody to tell
        let owners = match talk.ask(&Ask::Owners {}) {
            Ok(Told::Owners { people }) => people,
            _ => Vec::new(),
        };
        let said = HeardJobs {
            at: now(),
            jobs: work.jobs.into_iter().take(MOST_JOBS).collect(),
            owners,
        };
        held(&self.state).jobs.insert(id.into(), said);
        Ok(())
    }

    /// This box's accounts.
    fn accounts(&self) -> Result<Vec<Account>, String> {
        match self.door.ask(&Request::Accounts {})? {
            Response::Accounts { accounts, .. } => Ok(accounts),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// The role a person has on this box, if they have an account here.
    fn role_of(&self, person: &Person) -> Result<Option<Role>, String> {
        let accounts = self.accounts()?;
        let theirs = accounts
            .iter()
            .find(|account| work::same_person(&self.person(account), person));
        Ok(theirs.map(|account| account.role))
    }

    /// The jobs a box last said it has, if it ever did.
    pub fn jobs_of(&self, id: &str) -> Option<HeardJobs> {
        held(&self.state).jobs.get(id).cloned()
    }

    /// Whether this box has listened long enough to say who is not there.
    pub fn has_listened(&self) -> bool {
        self.began.elapsed() > QUIET + EVERY
    }

    /// The new boxes an Owner may accept.
    pub fn waiting(&self) -> Vec<Waiting> {
        held(&self.state).waiting.values().cloned().collect()
    }

    /// While this box waits: the digits other boxes' pages show for it.
    pub fn digits_here(&self) -> Vec<u32> {
        let state = held(&self.state);
        state
            .askers
            .iter()
            .filter(|asker| asker.when.elapsed() < DIGITS_LAST)
            .map(|asker| asker.digits)
            .collect()
    }

    /// Accepts the boxes with these ids, which an Owner saw and chose. What
    /// went wrong is said for each.
    pub fn accept(&self, ids: &[&str]) -> Vec<String> {
        let chosen: Vec<Waiting> = {
            let state = held(&self.state);
            ids.iter().filter_map(|id| state.waiting.get(*id).cloned()).collect()
        };
        let mut problems = Vec::new();
        if chosen.len() < ids.len() {
            problems.push("a box that was listed is not waiting any more".into());
        }
        for one in chosen {
            // an Owner chose it: it comes in as any box does, pass or none
            if let Err(why) = self.accept_one(&one, None) {
                problems.push(format!("the box {} did not join: {why}", &one.id[..4]));
            }
        }
        problems
    }

    /// With what it `shown` for a pass, it comes in by this box's pass, as
    /// a machine that only works: pipeosd adds it only while the pass holds.
    fn accept_one(&self, new: &Waiting, shown: Option<door::PassShown>) -> Result<(), String> {
        // the very box whose digits were shown, and no other at its address
        let mut talk = self.open(new.at, |who| *who == new.known_by)?;
        let (ed25519, ml_dsa_87) = new.known_by.as_text();
        let keys = Authority { ed25519, ml_dsa_87 };
        let no_disk = new.no_disk;
        let by_pass = shown.is_some();
        // several machines that come in by a pass come in at the same
        // moment, each asked by a thread of its own, and two may find the
        // same name free (2027-01-01: of three, one came in). The one that
        // is told so takes the next, from the list as it is by then
        let taken = cluster::NotDone::NameTaken.to_string();
        let mut tries = 0;
        loop {
            let name = {
                let state = held(&self.state);
                let taken: BTreeSet<&str> = state
                    .members
                    .now()
                    .into_iter()
                    .map(|(_, member)| member.name.as_str())
                    .collect();
                let free = (2_u32..).map(|number| format!("box-{number}"));
                free.into_iter()
                    .find(|name| !taken.contains(name.as_str()))
                    .unwrap_or_default()
            };
            let add = Request::AddMember {
                name,
                keys: keys.clone(),
                no_disk,
                pass: shown.clone(),
            };
            tries += 1;
            match self.change(&add) {
                Err(why) if why == taken && tries < 200 => {}
                done => break done?,
            }
        }
        let told = if by_pass {
            // the list, and not the authority: that is for boxes an Owner chose
            let members = held(&self.state).members.clone();
            talk.ask(&Ask::JoinToWork { members })
        } else {
            self.authority_for(&new.id).and_then(|authority| {
                let members = held(&self.state).members.clone();
                talk.ask(&Ask::Join { members, authority })
            })
        };
        if let Err(why) = told {
            // one that restarted has forgotten the digits: they are worked
            // out again, so that accepting it once more can succeed
            held(&self.state).waiting.remove(&new.id);
            // it may have the authority's key by now, so it is removed as any
            // other box is
            self.change(&Request::RemoveMember { id: new.id.clone() })?;
            return Err(why);
        }
        let mut state = held(&self.state);
        state.waiting.remove(&new.id);
        state.peers.insert(
            new.id.clone(),
            Peer {
                at: new.at,
                heard: Instant::now(),
                has_name: false,
                version: String::new(),
                well: None,
            },
        );
        Ok(())
    }

    /// When the box with this id was last heard: by this one, or by any
    /// other that answers.
    pub fn last_heard(&self, id: &str) -> Option<u64> {
        let heard = |boxes: &[Shown]| boxes.iter().find(|one| one.id == id).and_then(|one| one.seen);
        let members = self.members();
        let mine = heard(&members);
        let others = members.into_iter().filter(|one| !one.is_this && one.id != id).collect();
        let theirs = self.of_each(others, |one, at| {
            match self.ask_box(&one.id, at, &Ask::LastHeard { id: id.into() }) {
                Some(Told::LastHeard { at }) => at,
                _ => None,
            }
        });
        theirs.into_iter().filter_map(|(_, at)| at).chain(mine).max()
    }

    /// For a box that is about to take the place of `dead` (#433): asks each
    /// of the boxes `homes` for the accounts it had copied there, which it
    /// counts as copied to this one from then on.
    pub fn copies_of(&self, dead: &str, homes: &[Shown]) -> Vec<Copied> {
        let ask = Ask::InPlaceOf {
            id: dead.into(),
            only_look: false,
        };
        let said = self.of_each(homes.to_vec(), |one, at| self.ask_box(&one.id, at, &ask));
        let mut copies = Vec::new();
        for (one, said) in said {
            if let Some(Told::Copies { accounts }) = said {
                copies.extend(accounts.into_iter().map(|account| Copied {
                    from: one.id.clone(),
                    account,
                }));
            }
        }
        copies
    }

    /// The ids of those of `homes` that would hand theirs over now. One
    /// that has only just lost `dead` would not yet. Nothing changes there.
    pub fn would_hand_over(&self, dead: &str, homes: &[Shown]) -> Vec<String> {
        let ask = Ask::InPlaceOf {
            id: dead.into(),
            only_look: true,
        };
        let up = homes.iter().filter(|one| one.up).cloned().collect();
        let said = self.of_each(up, |one, at| self.ask_box(&one.id, at, &ask));
        said.into_iter()
            .filter(|(_, said)| matches!(said, Some(Told::Copies { .. })))
            .map(|(one, _)| one.id)
            .collect()
    }

    /// The other side of [`Boxes::copies_of`]: what this box had copied to
    /// `dead`, for the member `to` that takes its place. Not while `dead`
    /// answers here: its accounts are its own then.
    fn hand_over(&self, dead: &str, to: &str, only_look: bool) -> Result<Vec<AccountCopy>, String> {
        if !self.has_listened() || self.members().iter().any(|one| one.id == dead && one.up) {
            return Err("that box answers, or may".into());
        }
        let mut copies = Vec::new();
        if only_look {
            return Ok(copies);
        }
        for account in self.accounts()? {
            let had = account.copied_to.iter().any(|id| id == dead);
            if account.from.is_some() || !had {
                continue;
            }
            let copy = Request::CopyOfAccount {
                name: account.name.clone(),
                to: to.into(),
            };
            let Response::AccountCopy { account: copy } = self.door.ask(&copy)? else {
                return Err(NOT_AN_ANSWER.into());
            };
            let mut now = account.copied_to;
            now.retain(|id| id != to);
            now.push(to.into());
            self.door.ask(&Request::SetCopies {
                name: account.name,
                to: now,
            })?;
            copies.push(copy);
        }
        Ok(copies)
    }

    /// Takes a box out of the cluster, and tells it if it is there.
    pub fn remove(&self, id: &str) -> Result<(), String> {
        let at = held(&self.state).peers.get(id).map(|peer| peer.at);
        let name = self.members().into_iter().find(|one| one.id == id).map(|one| one.name);
        self.change(&Request::RemoveMember { id: id.into() })?;
        // what it was given is listed for the Owner from now on. The box is
        // out already, and the others are to hear that whatever becomes of
        // the list
        let note = Request::NoteTakenOut {
            id: id.into(),
            name: name.unwrap_or_default(),
        };
        let listed = self.door.ask(&note);
        self.tell_of_removal(id, at);
        listed
            .map(drop)
            .map_err(|why| format!("the box is taken out, but what it was given could not be listed: {why}"))
    }

    /// For a box that `pipeosd` took out by itself, when this one took its
    /// place (#433): the others are told at once, and so is it if it is there.
    /// What it was given is listed as for any that is taken out.
    pub fn replaced(&self, id: &str, name: &str) {
        let at = held(&self.state).peers.get(id).map(|peer| peer.at);
        let note = Request::NoteTakenOut {
            id: id.into(),
            name: format!("the old {name}"),
        };
        if let Err(why) = self.door.ask(&note) {
            eprintln!("pipeos: what {name} was given could not be listed: {why}");
        }
        match self.change(&Request::Cluster {}) {
            Ok(()) => self.tell_of_removal(id, at),
            Err(why) => eprintln!("pipeos: the others are not told yet: {why}"),
        }
    }

    /// Reads the member list again after `pipeosd` changed it for a request
    /// that was not made through here.
    pub fn list_changed(&self) -> Result<(), String> {
        self.change(&Request::Cluster {})
    }

    /// The other box that starts the machines with no disk, by its name, if
    /// one does.
    pub fn another_serves(&self) -> Option<String> {
        let state = held(&self.state);
        let id = state.members.serving().filter(|id| *id != self.id)?;
        state.members.get(id).map(|member| member.name.clone())
    }

    fn tell_of_removal(&self, id: &str, at: Option<Ipv4Addr>) {
        // the others first, so that there is nobody left who would listen to it
        let others: Vec<Ipv4Addr> = {
            let state = held(&self.state);
            let up = state.peers.iter().filter(|(_, peer)| peer.heard.elapsed() < QUIET);
            up.filter(|(other, _)| *other != id).map(|(_, peer)| peer.at).collect()
        };
        for other in others {
            // one that cannot be reached hears it when it is back
            let _ = self.greet(other);
        }
        if let Some(at) = at {
            let only = |who: &KnownBy| who.id() == id;
            if let Ok(mut talk) = self.open(at, only) {
                let mut here = self.here();
                here.members = here.members.only(id);
                let _ = talk.ask(&Ask::Here(here));
            }
        }
    }

    /// Copies an account to the boxes `to`, or takes the copies away from
    /// them. `had` are the boxes that have it already. It says which boxes
    /// have it afterwards, by id, and what went wrong with the others, by
    /// name.
    pub fn copy_account(
        &self,
        name: &str,
        had: &[String],
        to: &[String],
        take_away: bool,
    ) -> (Vec<String>, Vec<String>) {
        // those that are not asked keep what they have
        let mut have: Vec<String> = had.iter().filter(|id| !to.contains(id)).cloned().collect();
        let mut failed = Vec::new();
        for (id, box_name, at) in self.others() {
            if !to.contains(&id) {
                continue;
            }
            let has = had.contains(&id);
            let done = at.ok_or_else(|| "it does not answer".to_string()).and_then(|at| {
                let ask = if take_away {
                    Ask::DropAccount { name: name.into() }
                } else {
                    let copy = Request::CopyOfAccount {
                        name: name.into(),
                        to: id.clone(),
                    };
                    match self.door.ask(&copy)? {
                        Response::AccountCopy { account } => Ask::TakeAccount(account),
                        _ => return Err(crate::asks::NOT_AN_ANSWER.into()),
                    }
                };
                let known = |who: &KnownBy| who.id() == id;
                self.open(at, known)?.ask(&ask).map(drop)
            });
            match done {
                Ok(()) if take_away => {}
                Ok(()) => have.push(id),
                Err(why) => {
                    // what was there before is there still
                    if has {
                        have.push(id);
                    }
                    failed.push(format!("{box_name}: {why}"));
                }
            }
        }
        (have, failed)
    }

    /// Has `pipeosd` add to what the box `to` was given, and says all of
    /// it: the names of accounts and of keys.
    fn note_given(&self, to: &str, accounts: &[String], keys: &[String]) -> Result<(Vec<String>, Vec<String>), String> {
        let request = Request::Given {
            to: to.into(),
            accounts: accounts.to_vec(),
            keys: keys.to_vec(),
        };
        match self.door.ask(&request)? {
            Response::Given { accounts, keys } => Ok((accounts, keys)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    fn listed_as_taken_out(&self, request: &Request) -> Result<Vec<TakenOut>, String> {
        match self.door.ask(request)? {
            Response::TakenOut { boxes } => Ok(boxes),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// The boxes that were taken out and that no Owner is done with, as this
    /// box has them written down.
    pub fn taken_out(&self) -> Result<Vec<TakenOut>, String> {
        self.listed_as_taken_out(&Request::TakenOut {})
    }

    /// The same, after asking every other box what it gave them, which is
    /// written down here too. With it, the names of the boxes that did not
    /// say: what they gave may be missing.
    pub fn gather_taken_out(&self) -> Result<(Vec<TakenOut>, Vec<String>), String> {
        let mut silent = BTreeSet::new();
        for gone in self.taken_out()? {
            let others = self
                .members()
                .into_iter()
                .filter(|one| !one.is_this && one.id != gone.id)
                .collect();
            let said = self.of_each(others, |one, at| {
                self.ask_box(&one.id, at, &Ask::Given { id: gone.id.clone() })
            });
            for (one, said) in said {
                match said {
                    Some(Told::Given { accounts, keys }) => {
                        if !accounts.is_empty() || !keys.is_empty() {
                            self.note_given(&gone.id, &accounts, &keys)?;
                        }
                    }
                    _ => {
                        silent.insert(one.name);
                    }
                }
            }
        }
        Ok((self.taken_out()?, silent.into_iter().collect()))
    }

    /// An Owner is done with a box that was taken out.
    pub fn taken_out_done(&self, id: &str) -> Result<(), String> {
        self.listed_as_taken_out(&Request::TakenOutDone { id: id.into() })
            .map(drop)
    }

    /// Asks another box to install the newest version it is offered. False
    /// when it does not answer; an error is its own reason for not updating.
    pub fn ask_to_update(&self, id: &str) -> Result<bool, String> {
        let at = self.others().into_iter().find(|(other, ..)| other == id);
        let Some((_, _, Some(at))) = at else {
            return Ok(false);
        };
        let Ok(mut talk) = self.open(at, |who: &KnownBy| who.id() == id) else {
            return Ok(false);
        };
        talk.ask(&Ask::Update {}).map(|_| true)
    }

    /// For each other box, what going back would do there.
    pub fn back_plans(&self) -> Vec<(Shown, BackPlan)> {
        let others = self.members().into_iter().filter(|one| !one.is_this).collect();
        self.of_each(others, |one, at| {
            let known = |who: &KnownBy| who.id() == one.id;
            let mut talk = at
                .filter(|_| one.up)
                .and_then(|at| self.open(at, known).ok())
                .ok_or("it does not answer")?;
            match talk.ask(&Ask::BackPlan {}) {
                Ok(Told::BackPlan { version, lost }) => Ok((version, lost)),
                Ok(_) => Err(NOT_AN_ANSWER.into()),
                Err(why) if why == talk::NOT_ON_THE_LIST => {
                    Err("it runs a version that cannot be asked from here; go back on that box itself".into())
                }
                Err(why) => Err(why),
            }
        })
    }

    /// Asks another box to go back to `version`. False when it does not
    /// answer; an error is its own reason for not going.
    pub fn ask_to_go_back(&self, id: &str, version: &str) -> Result<bool, String> {
        let at = self.others().into_iter().find(|(other, ..)| other == id);
        let Some((_, _, Some(at))) = at else {
            return Ok(false);
        };
        let Ok(mut talk) = self.open(at, |who: &KnownBy| who.id() == id) else {
            return Ok(false);
        };
        let version = version.into();
        talk.ask(&Ask::Back { version }).map(|_| true)
    }

    /// Asks another box to shut down or restart. False when it does not
    /// answer; an error is its own reason for not doing it.
    pub fn ask_for_power(&self, id: &str, how: Power) -> Result<bool, String> {
        let at = self.others().into_iter().find(|(other, ..)| other == id);
        let Some((_, _, Some(at))) = at else {
            return Ok(false);
        };
        let Ok(mut talk) = self.open(at, |who: &KnownBy| who.id() == id) else {
            return Ok(false);
        };
        match talk.ask(&Ask::Power { how }) {
            Ok(_) => Ok(true),
            Err(why) if why == talk::NOT_ON_THE_LIST => {
                Err("it runs a version that cannot be asked from here; do it on that box itself".into())
            }
            Err(why) => Err(why),
        }
    }

    /// This box shuts down or restarts, for an Owner here or on another box
    /// of the cluster.
    pub fn power(&self, how: Power) -> Result<(), String> {
        if self.updating.load(Ordering::SeqCst) {
            return Err("it is updating".into());
        }
        match self.door.ask(&Request::Power { how })? {
            Response::PowerGoing {} => Ok(()),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// The version this box would go back to, and what would be lost.
    fn back_plan(&self) -> BackPlan {
        match self.door.ask(&Request::GoBackPlan {})? {
            Response::GoBackPlan { version, lost, .. } => Ok((version, lost)),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    /// Another box asked this one to go back to `version`. It is begun on a
    /// thread: the restart would cut off the answer.
    fn go_back_if_asked(self: &Arc<Self>, version: &str) -> Result<(), String> {
        let mut back = held(&self.back);
        match std::mem::take(&mut *back) {
            Back::Going => {
                *back = Back::Going;
                return Ok(());
            }
            Back::Failed(why) => return Err(why),
            Back::Not => {}
        }
        if self.updating.load(Ordering::SeqCst) {
            return Err("it is updating".into());
        }
        if self.back_plan()?.0 != version {
            return Err("the version it can go back to is another one now".into());
        }
        let begun = self.on_a_thread(|boxes| {
            // the others wait for it, as for an update
            boxes.set_updating(true);
            let why = match boxes.door.ask_within(&Request::GoBack {}, door::UPDATE_LIMIT) {
                Ok(Response::GoingBack { .. }) => return Ok(()),
                Ok(_) => NOT_AN_ANSWER.into(),
                Err(why) => why,
            };
            boxes.set_updating(false);
            *held(&boxes.back) = Back::Failed(why);
            Ok(())
        });
        if !begun {
            return Err("the box is busy".into());
        }
        *back = Back::Going;
        Ok(())
    }

    /// Whether a box of the cluster asked this one to update and nothing was
    /// begun yet. Said once.
    pub fn update_wanted(&self) -> bool {
        let mut asked = held(&self.update);
        let wanted = matches!(*asked, Asked::Waits);
        if wanted {
            *asked = Asked::Begun;
        }
        wanted
    }

    /// The update another box asked for did not work: it is told why when it
    /// asks again.
    pub fn update_failed(&self, why: &str) {
        let mut asked = held(&self.update);
        if matches!(*asked, Asked::Begun) {
            *asked = Asked::Failed(why.into());
        }
    }

    /// Says whether this box is on its way to another version, for the
    /// others to wait.
    pub fn set_updating(&self, updating: bool) {
        self.updating.store(updating, Ordering::SeqCst);
    }

    /// Why this box's update is to wait (#432): every other box that is
    /// updating or is not healthy, as "box-2, which is updating". Each that
    /// answers is asked now. One that is switched off is not waited for.
    pub fn held_back(&self) -> Vec<String> {
        let ask = |id: &str, at: Ipv4Addr| {
            let told = self
                .open(at, |who: &KnownBy| who.id() == id)
                .ok()?
                .ask(&Ask::Updating {});
            match told {
                Ok(Told::Updating { updating, well }) => Some((updating, well)),
                // one on a version from before this does not know the question
                _ => None,
            }
        };
        let answers: Vec<_> = thread::scope(|scope| {
            let asked: Vec<_> = self
                .others()
                .into_iter()
                .map(|(id, name, at)| scope.spawn(move || (at.and_then(|at| ask(&id, at)), at.is_some(), id, name)))
                .collect();
            asked.into_iter().filter_map(|asked| asked.join().ok()).collect()
        });
        let mut state = held(&self.state);
        answers
            .into_iter()
            .filter_map(|(answer, up, id, name)| {
                if answer == Some((false, Some(true))) {
                    state.left.remove(&id);
                }
                let left = state.left.get(&id);
                let away = left.is_some_and(|left| left.updating && left.at.elapsed() < AWAY_FOR_AN_UPDATE);
                let heard = state.peers.get(&id).filter(|_| up).and_then(|peer| peer.well);
                why_held(answer, away, heard).map(|why| format!("{name}, which {why}"))
            })
            .collect()
    }

    /// This box is about to stop (#432): it lets the name go and tells every
    /// box that is up, so that the next one takes it at once. It returns
    /// within [`TO_LEAVE`], whether or not they heard.
    pub fn leave(self: &Arc<Self>) {
        self.leaving.store(true, Ordering::SeqCst);
        {
            let mut state = held(&self.state);
            state.name.give_up();
            state.has_name = false;
            state.said = None;
        }
        let updating = self.updating.load(Ordering::SeqCst);
        let (done, heard) = mpsc::channel();
        let mut told = 0;
        for (id, _, at) in self.others() {
            let Some(at) = at else { continue };
            let done = done.clone();
            let begun = self.on_a_thread(move |boxes| {
                let said = boxes
                    .open(at, |who: &KnownBy| who.id() == id)
                    .and_then(|mut talk| talk.ask(&Ask::Leaving { updating }).map(drop));
                let _ = done.send(());
                said
            });
            told += usize::from(begun);
        }
        let until = Instant::now() + TO_LEAVE;
        for _ in 0..told {
            if heard
                .recv_timeout(until.saturating_duration_since(Instant::now()))
                .is_err()
            {
                break;
            }
        }
    }

    /// The other boxes of the cluster: id, name, and where it is if it answers.
    fn others(&self) -> Vec<(String, String, Option<Ipv4Addr>)> {
        let state = held(&self.state);
        let others = state.members.now().into_iter().filter(|(id, _)| *id != self.id);
        let at = |id: &str| {
            let peer = state.peers.get(id).filter(|peer| peer.heard.elapsed() < QUIET);
            peer.map(|peer| peer.at)
        };
        others
            .map(|(id, member)| (id.to_string(), member.name.clone(), at(id)))
            .collect()
    }

    /// Gives a key that an Owner typed in here to every other box, or with
    /// none has them forget it. It says what went wrong, by the box's name.
    pub fn share_key(&self, name: &str, value: Option<&door::Secret>) -> Vec<String> {
        let mut failed = Vec::new();
        for (id, box_name, at) in self.others() {
            // a machine that came in by a pass is given no key
            if held(&self.state).members.only_works(&id) {
                continue;
            }
            let done = at.ok_or_else(|| "it does not answer".to_string()).and_then(|at| {
                let ask = Ask::TakeKey {
                    name: name.into(),
                    value: value.cloned(),
                };
                let known = |who: &KnownBy| who.id() == id;
                let mut talk = self.open(at, known)?;
                // written down before it leaves. The key for ssh is the
                // public half, and nothing to replace
                if value.is_some() && name != door::REMOTE_SHARED_AS {
                    self.note_given(&id, &[], &[name.into()])?;
                }
                talk.ask(&ask).map(drop)
            });
            let what = if value.is_some() { "given to" } else { "taken back from" };
            match done {
                Ok(()) => eprintln!("pipeos: the key {name} was {what} the box {id}"),
                Err(why) => failed.push(format!("{box_name}: {why}")),
            }
        }
        failed
    }

    pub fn rename(&self, id: &str, name: &str) -> Result<(), String> {
        self.change(&Request::RenameMember {
            id: id.into(),
            name: name.into(),
        })
    }

    /// Gives a box a role in the team, or takes it away. The other boxes
    /// hear of it with the list, within seconds.
    pub fn give_role(&self, id: &str, role: Option<cluster::Role>) -> Result<(), String> {
        self.change(&Request::GiveRole { id: id.into(), role })
    }

    /// Makes the cluster a team: its first four boxes get the four roles.
    /// Not while a box runs an older version: the roles one version gives
    /// are not all known to the one before, and a box that met one it did
    /// not know lost its list (2026.12.1 and 2026.12.2 did).
    pub fn make_team(&self) -> Result<(), String> {
        let members = self.members();
        if let Some(old) = older(
            &release::Version::built_as_text(),
            members.iter().map(|one| (&*one.name, &*one.version)),
        ) {
            return Err(format!(
                "{old} runs an older version than this box: update it first, on its Updates page"
            ));
        }
        self.change(&Request::MakeTeam {})
    }

    // ---- every few seconds

    fn tick(self: &Arc<Self>) {
        // one that is about to stop says nothing more
        if self.leaving.load(Ordering::SeqCst) {
            return;
        }
        self.around.who();
        if let Err(why) = self.refresh() {
            eprintln!("pipeos: how the cluster is, is not known: {why}");
            return;
        }
        // a machine that came in by a pass leaves at the pass's end, and
        // switches off (#746)
        let until = held(&self.state).members.get(&self.id).and_then(|me| me.works_until);
        if until.is_some_and(|until| now() >= until) {
            eprintln!("pipeos: the pass this machine came in by has ended: it leaves the cluster and switches off");
            self.leave();
            if let Err(why) = self.power(Power::Off) {
                eprintln!("pipeos: it did not switch off: {why}");
            }
            return;
        }
        if let Err(why) = self.keep_seen() {
            eprintln!("pipeos: when the other boxes were last seen is not kept: {why}");
        }
        self.decide();
        self.call_to_count();
        let around = self.around.now();
        let (claimed, others, strangers) = {
            let state = held(&self.state);
            let others: Vec<(String, Option<Ipv4Addr>)> = state
                .members
                .now()
                .into_iter()
                .filter(|(id, _)| *id != self.id)
                .map(|(id, _)| (id.to_string(), state.peers.get(id).map(|peer| peer.at)))
                .collect();
            let known: BTreeSet<Ipv4Addr> = others.iter().filter_map(|(_, at)| *at).collect();
            let strangers: Vec<_> = around.into_iter().filter(|(ip, _)| !known.contains(ip)).collect();
            (state.claimed, others, strangers)
        };
        for at in others.iter().filter_map(|(_, at)| *at) {
            let _ = self.on_a_thread(move |boxes| boxes.greet(at));
        }
        // (a machine that came in by a pass asks nobody for their jobs)
        let asks = !held(&self.state).members.only_works(&self.id);
        for (id, _, at) in self.others().into_iter().filter(|_| asks) {
            let Some(at) = at else { continue };
            let due = {
                let mut state = held(&self.state);
                let due = state
                    .jobs_asked
                    .get(&id)
                    .is_none_or(|last| last.elapsed() >= JOBS_EVERY);
                if due {
                    state.jobs_asked.insert(id.clone(), Instant::now());
                }
                due
            };
            if due {
                let _ = self.on_a_thread(move |boxes| boxes.keep_jobs(&id, at));
            }
        }
        // a member whose address is not known, or is not its own any more
        let missing = {
            let state = held(&self.state);
            others
                .iter()
                .any(|(id, _)| state.peers.get(id).is_none_or(|peer| peer.heard.elapsed() > 2 * EVERY))
        };
        for (at, word) in strangers {
            match word {
                Word::Here if missing => self.on_a_thread(move |boxes| boxes.greet(at)),
                Word::Waits { .. } if claimed => self.on_a_thread(move |boxes| boxes.meet(at)),
                _ => false,
            };
        }
        let mut state = held(&self.state);
        state
            .waiting
            .retain(|_, one| one.seen.elapsed() < 4 * EVERY && one.began.elapsed() < DIGITS_LAST);
        state.askers.retain(|asker| asker.when.elapsed() < DIGITS_LAST);
        state.compares.retain(|(_, when)| when.elapsed() < DIGITS_LAST);
    }

    fn on_a_thread(self: &Arc<Self>, work: impl FnOnce(&Arc<Boxes>) -> Result<(), String> + Send + 'static) -> bool {
        let boxes = self.clone();
        // a box that does not answer is no news: it is shown as such
        thread::Builder::new().spawn(move || work(&boxes)).is_ok()
    }

    /// Reads what `pipeosd` has.
    fn refresh(&self) -> Result<(), String> {
        let Response::Accounts { accounts, .. } = self.door.ask(&Request::Accounts {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let Response::Name { name } = self.door.ask(&Request::Name {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let Response::Volume { state: volume, .. } = self.door.ask(&Request::Volume {})? else {
            return Err(NOT_AN_ANSWER.into());
        };
        self.change(&Request::Cluster {})?;
        let mut state = held(&self.state);
        state.claimed = !accounts.is_empty();
        state.shut = volume.is_some_and(door::VolumeState::is_shut);
        state.box_name = name;
        state.known = true;
        Ok(())
    }

    /// Tells `pipeosd` when the others were last heard and the jobs they
    /// said, each time: it holds that while these pages are started again,
    /// and says when it is written.
    fn keep_seen(&self) -> Result<(), String> {
        let (seen, jobs, read) = {
            let state = held(&self.state);
            let at = |(id, peer): (&String, &Peer)| (id.clone(), now().saturating_sub(peer.heard.elapsed().as_secs()));
            let seen: BTreeMap<String, u64> = state.peers.iter().map(at).collect();
            (seen, state.jobs.clone(), state.seen_read)
        };
        // a record that ends is dropped by pipeosd when it is told who was
        // heard, so it is told also when nobody was: these pages may have
        // started after the machine stopped
        let ends = held(&self.state).members.all().any(|(_, member)| member.ends.is_some());
        if read && seen.is_empty() && !ends {
            return Ok(());
        }
        let Response::Seen { seen, jobs } = self.door.ask(&Request::Seen { seen, jobs })? else {
            return Err(NOT_AN_ANSWER.into());
        };
        // and it was renewed or dropped while pipeosd answered
        if ends {
            self.change(&Request::Cluster {})?;
        }
        let mut state = held(&self.state);
        state.seen = seen;
        state.seen_read = true;
        for (id, said) in jobs {
            // one heard while this was on its way is later, and stays
            if state.jobs.get(&id).is_none_or(|mine| said.at > mine.at) {
                state.jobs.insert(id, said);
            }
        }
        Ok(())
    }

    /// Has the list or the authority changed, and knows how they are then.
    fn change(&self, request: &Request) -> Result<(), String> {
        let _one = held(&self.asking);
        self.take_in(&self.door.ask(request)?)
    }

    fn take_in(&self, answer: &Response) -> Result<(), String> {
        let Response::Cluster { members, authority, .. } = answer else {
            return Err(NOT_AN_ANSWER.into());
        };
        let mut state = held(&self.state);
        state.members.clone_from(members);
        state.authority.clone_from(authority);
        state.peers.retain(|id, _| members.get(id).is_some());
        state.jobs.retain(|id, _| members.get(id).is_some());
        state.left.retain(|id, _| members.get(id).is_some());
        Ok(())
    }

    /// Whether this box has the name `pipeos.local`, as things are now.
    fn decide(&self) {
        let now = self.began.elapsed();
        let free = now >= LISTEN_FIRST && self.around.name_is_free();
        let mut state = held(&self.state);
        let state = &mut *state;
        if self.leaving.load(Ordering::SeqCst) {
            return;
        }
        // a machine that came in by a pass never has the name
        if state.members.only_works(&self.id) {
            state.said = None;
            state.has_name = false;
            return;
        }
        let order: Vec<&str> = state
            .members
            .now()
            .into_iter()
            .filter(|(_, member)| member.works_until.is_none())
            .map(|(id, _)| id)
            .collect();
        if state.claimed || state.members.now().len() > 1 {
            state.said = state.name.decide(&order, now);
            state.has_name = state.said.is_some();
        } else {
            state.said = None;
            state.has_name = free;
        }
    }

    fn names(&self) -> BTreeSet<String> {
        let state = held(&self.state);
        let shared = state.has_name.then(|| "pipeos".to_string());
        state.box_name.iter().cloned().chain(shared).collect()
    }

    fn word(&self) -> Option<Word> {
        let state = held(&self.state);
        state.known.then(|| {
            if state.claimed || state.members.now().len() > 1 {
                Word::Here
            } else if state.shut {
                Word::Shut
            } else {
                Word::Waits {
                    has_name: state.has_name,
                }
            }
        })
    }

    fn here(&self) -> Here {
        let state = held(&self.state);
        Here {
            said: state.said,
            members: state.members.clone(),
            authority: state.authority.clone(),
            version: release::Version::built_as_text(),
            well: state.well,
        }
    }

    /// The authority, for another member.
    fn authority_for(&self, id: &str) -> Result<door::SharedAuthority, String> {
        match self.door.ask(&Request::SharedAuthority { to: id.into() })? {
            Response::SharedAuthority { authority } => Ok(authority),
            _ => Err(NOT_AN_ANSWER.into()),
        }
    }

    // ---- opening a link

    fn open(&self, at: Ipv4Addr, known: impl Fn(&KnownBy) -> bool) -> Result<Talk, String> {
        let stream =
            TcpStream::connect_timeout(&SocketAddr::from((at, PORT)), TO_CONNECT).map_err(|e| e.to_string())?;
        // what is asked is one line, sent at once
        stream.set_nodelay(true).map_err(|e| e.to_string())?;
        let stream = Timed::new(stream, Instant::now() + TO_ANSWER);
        Ok(Talk::over(
            Link::open(&self.me, stream, known).map_err(|e| e.to_string())?,
        ))
    }

    /// Says to a member that this box is here, and hears how it is.
    fn greet(&self, at: Ipv4Addr) -> Result<(), String> {
        let members = held(&self.state).members.clone();
        let mut talk = self.open(at, |who| members.get(&who.id()).is_some())?;
        let Told::Here(here) = talk.ask(&Ask::Here(self.here()))? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let other_authority = here.authority != held(&self.state).authority;
        let from = talk.link.peer().id();
        self.heard(&from, at, here)?;
        // a machine that came in by a pass has an authority of its own, which
        // nobody takes, and is given nobody's
        let by_pass = {
            let state = held(&self.state);
            state.members.only_works(&from) || state.members.only_works(&self.id)
        };
        if other_authority
            && !by_pass
            && held(&self.state).members.get(&from).is_some()
            && let Told::Authority(authority) = talk.ask(&Ask::Authority {})?
        {
            self.change(&Request::TakeAuthority { from, authority })?;
        }
        Ok(())
    }

    /// Takes in what a member said about itself.
    fn heard(&self, from: &str, at: Ipv4Addr, here: Here) -> Result<(), String> {
        // what a machine that came in by a pass says of the list is not
        // taken in: nobody chose it
        let by_pass = held(&self.state).members.only_works(from);
        if !by_pass && here.members != held(&self.state).members {
            self.change(&Request::MergeMembers {
                from: from.into(),
                members: here.members,
            })?;
        }
        let now = self.began.elapsed();
        let mut state = held(&self.state);
        let stopping = state
            .left
            .get(from)
            .is_some_and(|left| left.at.elapsed() < STILL_SPEAKS);
        if stopping {
            return Ok(());
        }
        // back, and well on whatever it restarted into
        if here.well == Some(true) {
            state.left.remove(from);
        }
        if state.members.get(from).is_some() {
            state.name.heard(from, here.said, now);
            state.peers.insert(
                from.into(),
                Peer {
                    at,
                    heard: Instant::now(),
                    has_name: here.said.is_some(),
                    version: here.version.chars().take(40).collect(),
                    well: here.well,
                },
            );
        }
        Ok(())
    }

    /// Works out six digits with a box that waits, once, and lists it.
    fn meet(&self, at: Ipv4Addr) -> Result<(), String> {
        {
            let mut state = held(&self.state);
            if let Some(one) = state.waiting.values_mut().find(|one| one.at == at) {
                one.seen = Instant::now();
                return Ok(());
            }
            if state.waiting.len() >= MOST_WAITING {
                return Ok(());
            }
        }
        self.may_compare(at)?;
        let mut talk = self.open(at, |_| true)?;
        let mine = password::token().map_err(|e| e.to_string())?;
        let compare = Ask::Compare {
            commitment: talk::commitment(&mine),
        };
        let Told::Number {
            number,
            model,
            no_disk,
            proof,
        } = talk.ask(&compare)?
        else {
            return Err(NOT_AN_ANSWER.into());
        };
        let Told::Compared {} = talk.ask(&Ask::Reveal { number: mine.clone() })? else {
            return Err(NOT_AN_ANSWER.into());
        };
        let known_by = talk.link.peer();
        let digits = talk::digits(&talk.link.tied(), &self.me.known_by(), &known_by, (&mine, &number));
        let one = Waiting {
            id: known_by.id(),
            model: model.chars().filter(|c| !c.is_control()).take(60).collect(),
            no_disk,
            digits,
            shown: proof.map(|proof| door::PassShown {
                proof,
                tied: password::hex(&talk.link.tied()),
            }),
            at,
            known_by,
            began: Instant::now(),
            seen: Instant::now(),
        };
        held(&self.state).waiting.insert(one.id.clone(), one.clone());
        // it was started with a pass, and this box has one that holds: it
        // comes in now, with no Owner's yes for it. If the pass is another
        // box's, or full, it waits as any machine does
        if let Some(shown) = one.shown.clone()
            && matches!(self.door.ask(&Request::Pass {}), Ok(Response::Pass { pass: Some(_) }))
        {
            match self.accept_one(&one, Some(shown)) {
                Ok(()) => eprintln!("pipeos: the machine {} came in by this box's pass", &one.id[..4]),
                Err(why) => eprintln!(
                    "pipeos: the machine {} did not come in by the pass: {why}",
                    &one.id[..4]
                ),
            }
        }
        Ok(())
    }

    // ---- answering a link

    fn listen(self: Arc<Self>, at: &TcpListener) {
        loop {
            let Ok((stream, SocketAddr::V4(from))) = at.accept() else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let from = *from.ip();
            let a_member = self.is_at_a_member(from);
            {
                let mut links = held(&self.links);
                let all: usize = links.1.values().sum();
                let room = if a_member { LINKS } else { LINKS - FOR_MEMBERS };
                let its = links.1.get(&from).copied().unwrap_or(0);
                if all >= room || its >= LINKS_EACH || !a_member && !links.0.allows(IpAddr::V4(from)) {
                    continue;
                }
                links.1.insert(from, its + 1);
            }
            let boxes = self.clone();
            let served = thread::Builder::new().spawn(move || {
                let _ = boxes.converse(stream, from);
                boxes.link_ended(from);
            });
            if served.is_err() {
                self.link_ended(from);
            }
        }
    }

    /// Whether a member was last heard from this address.
    fn is_at_a_member(&self, ip: Ipv4Addr) -> bool {
        held(&self.state).peers.values().any(|peer| peer.at == ip)
    }

    fn link_ended(&self, from: Ipv4Addr) {
        let mut links = held(&self.links);
        let left = links.1.get(&from).map_or(0, |its| its.saturating_sub(1));
        if left == 0 {
            links.1.remove(&from);
        } else {
            links.1.insert(from, left);
        }
    }

    /// Whether digits may be begun once more, which counts as a time.
    fn may_compare(&self, from: Ipv4Addr) -> Result<(), String> {
        let mut state = held(&self.state);
        state.compares.retain(|(_, when)| when.elapsed() < DIGITS_LAST);
        let its = state.compares.iter().filter(|(at, _)| *at == from).count();
        if state.compares.len() >= COMPARES || its >= COMPARES_EACH {
            return Err("that was too often, try again in ten minutes".into());
        }
        state.compares.push((from, Instant::now()));
        Ok(())
    }

    /// Whether this box waits to be accepted.
    fn waits(&self) -> bool {
        let state = held(&self.state);
        state.known && !state.claimed && state.members.now().len() == 1
    }

    fn converse(self: &Arc<Self>, stream: TcpStream, from: Ipv4Addr) -> io::Result<()> {
        stream.set_nodelay(true)?;
        let stream = Timed::new(stream, Instant::now() + TO_ANSWER);
        let waits = self.waits();
        // a box that was removed is heard too: it is told that it was
        let listed = held(&self.state).members.clone();
        let is_listed = |who: &KnownBy| listed.all().any(|(id, _)| id == who.id());
        let mut talk = Talk::over(Link::accept(&self.me, stream, |who| waits || is_listed(who))?);
        let peer = talk.link.peer().id();
        // the digits being worked out on this link
        let mut comparing: Option<(String, String)> = None;
        let is_a_member = || held(&self.state).members.get(&peer).is_some();
        let mut from_a_stranger = 0;
        loop {
            let heard = if is_a_member() {
                talk.hear()
            } else if from_a_stranger < STRANGER_QUESTIONS {
                from_a_stranger += 1;
                talk.hear_at_most(LONGEST_FROM_A_STRANGER)
            } else {
                return Ok(());
            };
            let ask: Ask = match heard {
                Ok(ask) => ask,
                Err(e) if e.kind() == io::ErrorKind::InvalidData => {
                    return talk.say(&Told::No {
                        why: talk::NOT_ON_THE_LIST.into(),
                    });
                }
                Err(_) => return Ok(()),
            };
            let told = match ask {
                Ask::Count(piece) if is_a_member() && !held(&self.state).members.only_works(&peer) => {
                    self.count_for(&mut talk, piece)
                }
                ask => self.told(ask, &talk.link, from, &mut comparing),
            };
            // anyone else has had all the time there is, and so has a member
            // that was removed meanwhile
            if is_a_member() {
                talk.link.set_until(Instant::now() + TO_ANSWER);
            }
            talk.say(&told.unwrap_or_else(|why| Told::No { why }))?;
        }
    }

    /// The answer to one question. Which questions a box may ask depends on
    /// what it is: this is the whole table.
    fn told(
        self: &Arc<Self>,
        ask: Ask,
        link: &Link,
        from: Ipv4Addr,
        comparing: &mut Option<(String, String)>,
    ) -> Result<Told, String> {
        let peer = link.peer();
        let id = peer.id();
        let (member, removed) = {
            let state = held(&self.state);
            (state.members.get(&id).is_some(), state.members.was_removed(&id))
        };
        // a box that is about to stop is not to be taken to be here still
        let leaving = self.leaving.load(Ordering::SeqCst);
        // a machine that came in by a pass says that it is here, how it is
        // and that it leaves. It is given work; it asks for nothing (#746)
        if held(&self.state).members.only_works(&id)
            && !matches!(ask, Ask::Here(_) | Ask::Updating {} | Ask::Leaving { .. })
        {
            return Err("this machine came in by a pass: it is given work, and may ask for nothing".into());
        }
        match ask {
            Ask::Here(here) if member && !leaving => {
                self.heard(&id, from, here)?;
                Ok(Told::Here(self.here()))
            }
            Ask::Here(_) if removed => Ok(Told::Here(Here {
                said: None,
                members: held(&self.state).members.only(&id),
                authority: String::new(),
                version: String::new(),
                well: None,
            })),
            Ask::Authority {} if member => Ok(Told::Authority(self.authority_for(&id)?)),
            Ask::Work {} if member => Ok(Told::Work(work::of(&self.door)?)),
            Ask::WorkFor(person) if member => Ok(match self.role_of(&person)? {
                Some(role) => Told::Work(work::of(&self.door)?.for_role(role)),
                None => Told::NoAccount {},
            }),
            Ask::FilesFor(person) if member => Ok(match self.role_of(&person)? {
                // as on this box's own Files page
                Some(Role::Viewer) => Told::Closed {},
                Some(_) => Told::Files {
                    files: work::files(&self.door)?,
                },
                None => Told::NoAccount {},
            }),
            Ask::Given { id: gone } if member => {
                let (accounts, keys) = self.note_given(&gone, &[], &[])?;
                Ok(Told::Given { accounts, keys })
            }
            Ask::Owners {} if member => Ok(Told::Owners {
                people: self
                    .accounts()?
                    .iter()
                    .filter(|account| account.role == Role::Owner)
                    .map(|account| self.person(account))
                    .collect(),
            }),
            Ask::LastHeard { id } if member => Ok(Told::LastHeard {
                at: self
                    .members()
                    .into_iter()
                    .find(|one| one.id == id)
                    .and_then(|one| one.seen),
            }),
            Ask::InPlaceOf { id: dead, only_look } if member => Ok(Told::Copies {
                accounts: self.hand_over(&dead, &id, only_look)?,
            }),
            // whether it is a member still, pipeosd looks at again
            Ask::TakeAccount(account) if member => {
                self.door.ask(&Request::TakeAccount { from: id, account })?;
                Ok(Told::Done {})
            }
            Ask::DropAccount { name } if member => {
                self.door.ask(&Request::DropAccount { from: id, name })?;
                Ok(Told::Done {})
            }
            // a cluster key of pipe's: this box asks pipe for its own name
            // there, and keeps the key for that. The cluster key it forgets
            Ask::TakeKey {
                name,
                value: Some(cluster_key),
            } if member && name == door::PIPE_CLUSTER_SHARED_AS => {
                let (key, nick) = crate::pipe_key::enroll(&cluster_key, &self.name_at_pipe())?;
                self.door.ask(&Request::TakeKey {
                    from: id.clone(),
                    name: "PIPE_RELAY_TOKEN".into(),
                    value: Some(key),
                })?;
                // a key typed there is there too
                self.note_given(&id, &[], &[name])?;
                eprintln!("pipeos: this box is {nick} at pipe");
                Ok(Told::Done {})
            }
            Ask::TakeKey { name, value } if member => {
                // a key typed there is there too
                if value.is_some() && name != door::REMOTE_SHARED_AS {
                    self.note_given(&id, &[], std::slice::from_ref(&name))?;
                }
                self.door.ask(&Request::TakeKey { from: id, name, value })?;
                Ok(Told::Done {})
            }
            // what is installed is this box's own business still: the newest
            // version its own list offers, checked as ever. The pages begin it
            Ask::Update {} if member => {
                let mut asked = held(&self.update);
                match std::mem::take(&mut *asked) {
                    Asked::Failed(why) => Err(why),
                    Asked::No => {
                        *asked = Asked::Waits;
                        Ok(Told::Done {})
                    }
                    going => {
                        *asked = going;
                        Ok(Told::Done {})
                    }
                }
            }
            Ask::BackPlan {} if member => {
                let (version, lost) = self.back_plan()?;
                Ok(Told::BackPlan { version, lost })
            }
            Ask::Back { version } if member => {
                self.go_back_if_asked(&version)?;
                Ok(Told::Done {})
            }
            Ask::Power { how } if member => {
                self.power(how)?;
                Ok(Told::Done {})
            }
            Ask::Updating {} if member && !leaving => Ok(Told::Updating {
                updating: self.updating.load(Ordering::SeqCst),
                well: held(&self.state).well,
            }),
            Ask::Leaving { updating } if member => {
                {
                    let mut state = held(&self.state);
                    state.name.leaving(&id);
                    if let Some(peer) = state.peers.get_mut(&id) {
                        peer.has_name = false;
                    }
                    let left = Left {
                        at: Instant::now(),
                        updating,
                    };
                    state.left.insert(id, left);
                }
                // the next in the order takes the name now
                self.decide();
                Ok(Told::Done {})
            }
            Ask::Compare { commitment } if self.waits() => {
                self.may_compare(from)?;
                let number = password::token().map_err(|e| e.to_string())?;
                *comparing = Some((commitment, number.clone()));
                // read once: whoever asks is a stranger
                let model = self
                    .model
                    .get_or_init(|| match self.door.ask(&Request::HardwareFacts {}) {
                        Ok(Response::HardwareFacts { model, serial, .. }) => label(model.as_deref(), serial.as_deref()),
                        _ => label(None, None),
                    });
                let model = model.clone();
                let no_disk = matches!(self.door.ask(&Request::NoDisk {}), Ok(Response::NoDisk { none: true }));
                let tied = password::hex(&link.tied());
                let proof = match self.door.ask(&Request::PassProof { tied }) {
                    Ok(Response::PassProof { proof }) => proof,
                    _ => None,
                };
                Ok(Told::Number {
                    number,
                    model,
                    no_disk,
                    proof,
                })
            }
            Ask::Reveal { number } if self.waits() => {
                let (commitment, mine) = comparing.take().ok_or("there is nothing to compare")?;
                if talk::commitment(&number) != commitment {
                    return Err("that is not the number that was promised".into());
                }
                let digits = talk::digits(&link.tied(), &peer, &self.me.known_by(), (&number, &mine));
                {
                    let mut state = held(&self.state);
                    // one for each address: keys cost nothing to make
                    state
                        .askers
                        .retain(|asker| asker.at != from && asker.when.elapsed() < DIGITS_LAST);
                    if state.askers.len() >= MOST_ASKERS {
                        return Err("too many boxes have asked this one".into());
                    }
                    state.askers.push(Asker {
                        at: from,
                        known_by: peer,
                        digits,
                        when: Instant::now(),
                    });
                }
                let _ = self.door.ask(&Request::ShowDigits { digits });
                Ok(Told::Compared {})
            }
            Ask::Join { members, authority } if self.waits() => {
                let met = held(&self.state)
                    .askers
                    .iter()
                    .any(|asker| asker.known_by == peer && asker.when.elapsed() < DIGITS_LAST);
                if !met || members.get(&id).is_none() {
                    return Err("this box has not worked out its digits with that one".into());
                }
                self.change(&Request::Join { members, authority })?;
                let mut state = held(&self.state);
                state.askers.clear();
                state.has_name = false;
                state.said = None;
                // it listens before it would take the name
                state.name = Name::new(&self.id, self.began.elapsed());
                Ok(Told::Joined {})
            }
            Ask::JoinToWork { members } if self.waits() => {
                let met = held(&self.state)
                    .askers
                    .iter()
                    .any(|asker| asker.known_by == peer && asker.when.elapsed() < DIGITS_LAST);
                if !met || !members.only_works(&self.id) {
                    return Err("this machine has not shown that box a pass".into());
                }
                self.change(&Request::JoinToWork { members })?;
                let mut state = held(&self.state);
                state.askers.clear();
                state.has_name = false;
                state.said = None;
                state.name = Name::new(&self.id, self.began.elapsed());
                Ok(Told::Joined {})
            }
            _ => Err("that is not something this box may ask".into()),
        }
    }
}

/// Why a box holds another's update back, if it does: by what it `answered`
/// now, whether it went `away` to restart for a version, and the health it
/// was last `heard` to have while it is up.
fn why_held(answered: Option<(bool, Option<bool>)>, away: bool, heard: Option<bool>) -> Option<&'static str> {
    const UPDATING: &str = "is updating";
    const UNWELL: &str = "is not healthy";
    match answered {
        Some((true, _)) => Some(UPDATING),
        Some((false, Some(false))) => Some(UNWELL),
        Some((false, Some(true))) => None,
        // back, and not judged yet, or not back
        Some((false, None)) | None if away => Some(UPDATING),
        Some((false, None)) => None,
        None => (heard == Some(false)).then_some(UNWELL),
    }
}

/// The clock, in seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

fn identity(door: &Asks) -> Result<Identity, String> {
    let Response::Identity { ed25519, ml_dsa_87 } = door.ask(&Request::Identity {})? else {
        return Err(NOT_AN_ANSWER.into());
    };
    let seed = |text: &str| {
        password::unhex(text)
            .and_then(|seed| seed.try_into().ok())
            .ok_or("the keys are damaged")
    };
    Identity::from_seeds(&seed(ed25519.text())?, &seed(ml_dsa_87.text())?).map_err(|e| e.to_string())
}

/// What a box that has no name yet is called in another box's list: what
/// the machine is, and the end of the serial number on its sticker, which
/// tells two of the same model apart.
fn label(model: Option<&str>, serial: Option<&str>) -> String {
    let model = model.unwrap_or("A box");
    let all: Vec<char> = serial.unwrap_or_default().trim().chars().collect();
    if all.is_empty() {
        return model.into();
    }
    let end: String = all[all.len().saturating_sub(4)..].iter().collect();
    format!("{model}, serial ends {end}")
}

/// The first box that says an older version than `mine`. A box that says
/// none, or a build that is not a release, is not held to be older.
fn older<'a>(mine: &str, boxes: impl Iterator<Item = (&'a str, &'a str)>) -> Option<&'a str> {
    let mine: release::Version = mine.parse().ok()?;
    boxes
        .filter_map(|(name, version)| Some((name, version.parse::<release::Version>().ok()?)))
        .find(|(_, version)| *version < mine)
        .map(|(name, _)| name)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `scripts/check-cluster` runs this as one of its boxes, whose door is
    /// PIPEOS_ASK_DOOR: it sends the line PIPEOS_ASK to the member at
    /// PIPEOS_ASK_AT as a box does, and prints the answer. A box that asks
    /// what is not on the list cannot be made with the program itself.
    #[test]
    #[ignore = "run by scripts/check-cluster, which has the boxes"]
    fn ask_a_member() {
        let given = |name| std::env::var(name).unwrap();
        let door = Asks::at(std::path::Path::new(&given("PIPEOS_ASK_DOOR")));
        let me = identity(&door).unwrap();
        let at: Ipv4Addr = given("PIPEOS_ASK_AT").parse().unwrap();
        let stream = TcpStream::connect_timeout(&SocketAddr::from((at, PORT)), TO_CONNECT).unwrap();
        let stream = Timed::new(stream, Instant::now() + TO_ANSWER);
        let mut talk = Talk::over(Link::open(&me, stream, |_| true).unwrap());
        let ask: serde_json::Value = serde_json::from_str(&given("PIPEOS_ASK")).unwrap();
        talk.say(&ask).unwrap();
        let told: serde_json::Value = talk.hear().unwrap();
        println!("answered {told}");
    }

    #[test]
    fn an_update_waits_for_a_box_that_is_updating_or_unwell_and_for_no_other() {
        let why = super::why_held;
        assert_eq!(why(Some((true, Some(true))), false, None), Some("is updating"));
        assert_eq!(why(Some((false, Some(false))), false, None), Some("is not healthy"));
        // away for a version, or back and not judged yet
        assert_eq!(why(None, true, None), Some("is updating"));
        assert_eq!(why(Some((false, None)), true, None), Some("is updating"));
        // one on an older version, by what it was last heard to say
        assert_eq!(why(None, false, Some(false)), Some("is not healthy"));
        // switched off, or well
        assert_eq!(why(None, false, None), None);
        assert_eq!(why(Some((false, Some(true))), true, None), None);
    }

    #[test]
    fn a_team_is_not_made_while_a_box_runs_an_older_version() {
        let boxes = [("desk", "2026.12.3"), ("back", "2026.12.2"), ("new", "")];
        assert_eq!(super::older("2026.12.3", boxes.into_iter()), Some("back"));
        assert_eq!(super::older("2026.12.2", boxes.into_iter()), None);
        assert_eq!(super::older("unreleased", boxes.into_iter()), None);
    }

    #[test]
    fn two_boxes_of_one_model_are_told_apart_by_their_serial_numbers() {
        assert_eq!(
            super::label(Some("ThinkCentre M920q"), Some("MJ0ABCDE")),
            "ThinkCentre M920q, serial ends BCDE"
        );
        assert_eq!(super::label(Some("ThinkCentre M920q"), None), "ThinkCentre M920q");
        assert_eq!(super::label(None, Some("7")), "A box, serial ends 7");
    }
}
