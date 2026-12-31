//! The manual on the box (#422): one short page for each task, and the list
//! of the warnings that lead to one.
//!
//! A warning names its page by [`Topic`], so one that leads to a page that
//! is not there does not build. The pages are for somebody in an office:
//! one screen each, in the words the buttons have. A handout is the same
//! tasks, those one role can do, laid out for paper.

use door::{Account, Role};

use super::Web;
use super::html::{
    Look, alone, buttons, group, icon, link_button, manual, named_paragraph, on_screen_only, page_link, paper,
    paragraph, sheet_task, steps, text_link, title as heading_of_page, what_to_do, what_to_do_line,
};
use super::http::{Answer, Asked};
use super::pages::sorry;

/// Where the list of pages is.
pub const INDEX: &str = "/help";
/// Where one page is, named by `page`.
pub const ONE: &str = "/help/one";
/// Where one role's handout is, named by `role`.
pub const PRINT: &str = "/help/print";

/// The roles there is a handout for, by the name in the address.
const HANDOUTS: &[(&str, &str, Role)] = &[
    ("viewer", "For a Viewer", Role::Viewer),
    ("reviewer", "For a Reviewer", Role::Reviewer),
    ("owner", "For an Owner", Role::Owner),
];

/// The list of the box's programs, as a release tries them (#440).
const TOOLBOX: &str = include_str!("../../../../image/toolbox");

/// What one page says.
pub struct Text {
    /// Its name in the address.
    pub slug: &'static str,
    pub title: &'static str,
    /// Whether someone who is not signed in may read it: a warning that
    /// leads to it is shown to them.
    pub open: bool,
    /// The page of the dashboard where it is done.
    pub at: Option<(&'static str, &'static str)>,
    /// What a task asks of the box, as a method and a path: a role's handout
    /// has the task if `routes` lets that role ask it. A page one may open is
    /// not enough: a Viewer opens Results and approves nothing. Those that
    /// need the recovery code ask for what makes one. `None`: not a task.
    pub does: Option<(&'static str, &'static str)>,
    pub lead: &'static str,
    pub steps: &'static [&'static str],
    pub after: &'static [&'static str],
}

macro_rules! topics {
    ($($name:ident { $($field:tt)* })*) => {
        /// The pages there are.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Topic {
            $($name,)*
        }

        impl Topic {
            pub const ALL: &[Topic] = &[$(Topic::$name,)*];

            pub fn text(self) -> Text {
                match self {
                    $(Topic::$name => Text { $($field)* },)*
                }
            }
        }
    };
}

topics! {
    // ---- the tasks, in the order of the list
    Setup {
        slug: "set-up", title: "Set the box up", open: true, at: None,
        does: Some(("POST", "/recovery-code/kept")),
        lead: "A new box asks for this the first time you open it.",
        steps: &[
            "Plug the box into the office network and switch it on.",
            "On a computer, open pipeos.local. The browser warns you, as it has not met this box: go on to the page.",
            "Name the box, then press Continue.",
            "Type your name and a password of 12 characters or more. Press Continue. You are the Owner.",
            "Write the 24 words of the recovery code on paper, then press I have written it down.",
            "Press Open the first screen.",
        ],
        after: &["Add a second Owner soon, so that the box does not depend on one person."],
    }
    People {
        slug: "people", title: "Add a person", open: false, at: Some(("/users", "Open Users")),
        does: Some(("POST", "/users/add")),
        lead: "Only an Owner can do this.",
        steps: &[
            "Open Users.",
            "Under Add someone, type their name and a password of 12 characters or more.",
            "Choose a role, then press Add.",
            "Give them the password. They can change it on the page with their name.",
        ],
        after: &[
            "Viewer: sees how the box is, and approved results.",
            "Reviewer: also approves or rejects results, asks for jobs, and puts and takes office files.",
            "Owner: everything. A box has two Owners at most.",
            "To change or take away access, use Change a role or Remove.",
        ],
    }
    AddJob {
        slug: "add-a-job", title: "Add a job", open: false, at: Some(("/jobs", "Open Jobs")),
        does: Some(("POST", "/jobs/save")),
        lead: "A job is a list of steps, called a script, that the box runs for you. An Owner adds it.",
        steps: &[
            "Open Jobs and press New job.",
            "Type a short name.",
            "Put the script you were given under Script.",
            "Tick the days and set the time. With no day ticked, it runs only when you ask.",
            "Press Save, then Run now to try it.",
        ],
        after: &[
            "If it uses a key: type it in under Secrets, then on the job's page tick Hand it the key and press Save.",
            "What it makes waits under Results until somebody approves it.",
            "To take a job away, press Remove on its page.",
            "To have what is approved put in Office files too, press Put it there too on the job's page.",
            "If it needs a website, the first page asks you. Press Allow only if the job should use that site.",
        ],
    }
    Review {
        slug: "review", title: "Review a result", open: false, at: Some(("/results", "Open Results")),
        does: Some(("POST", "/results/approve")),
        lead: "A Reviewer or an Owner looks at what a job made before others see it.",
        steps: &[
            "Open Results.",
            "Under the job that waits for approval, open each file and read it.",
            "Press Approve if it is right. Everybody on the box can then see it.",
            "Press Reject if it is wrong. Its files are erased.",
        ],
        after: &[
            "Tell an Owner what was wrong, so the job can be put right.",
            "An Owner can trust a job, on its page under Jobs. Its results are then published with nobody looking first, until they press Hold results.",
        ],
    }
    Ask {
        slug: "ask-for-a-job", title: "Ask for a job", open: false, at: Some(("/requests", "Open Requests")),
        does: Some(("POST", "/requests/ask")),
        lead: "A Reviewer asks here. An Owner sees what was asked on the same page, and answers.",
        steps: &[
            "Open Requests.",
            "Type a short name.",
            "Say what it should do and how often: what it starts from, what you want back and who looks at it.",
            "Press Send.",
        ],
        after: &[
            "The answer is shown on your first page.",
            "An Owner presses Yes or No. Make this job opens a new job for them to fill in.",
        ],
    }
    Files {
        slug: "files", title: "Put a file on the box", open: false, at: Some(("/files", "Open Files")),
        does: Some(("POST", "/files/put")),
        lead: "A Reviewer or an Owner can do this. Jobs can read these files and cannot change them.",
        steps: &[
            "Open Files.",
            "Under Office files, choose the file from your computer.",
            "Press Add. A file is at most 32 MB.",
        ],
        after: &[
            "To read one, press Open.",
            "Delete moves a file to the Bin, where it stays for 30 days.",
            "To get it back, find it under Bin and press Put back.",
            "If a newer file has the same name, delete that one first.",
        ],
    }
    Backup {
        slug: "back-up", title: "Back up to a USB drive", open: false, at: Some(("/backup", "Open Backup")),
        does: Some(("POST", "/backup/now")),
        lead: "Only an Owner can do this. You need a USB drive of 8 GB or more, used for nothing else.",
        steps: &[
            "Plug the drive into the box.",
            "Open Backup.",
            "Press Back up now next to the drive. Everything else on the drive is erased.",
            "Wait until the page says the last backup worked.",
        ],
        after: &[
            "Leave the drive plugged in. The box then backs up every day by itself.",
            "To have it done at night, set the time and time zone on the Backup page and press Save.",
            "To open a backup you need the recovery code. Keep it on paper.",
            "If the page asks for a new recovery code first, make one under Users.",
        ],
    }
    BringBack {
        slug: "bring-a-box-back", title: "Bring a box back", open: true, at: None,
        does: Some(("POST", "/users/recovery-code")),
        lead: "Use this when a box is broken or lost. You need a new box, the backup drive and the old box's recovery code.",
        steps: &[
            "Switch the new box on, with the backup drive plugged in.",
            "Open pipeos.local.",
            "Press Bring this box back from a backup instead.",
            "Choose the drive.",
            "Type the 24 words of the recovery code, in their order.",
            "Press Continue, and read what is lost.",
            "Press Bring it back. The box restarts.",
        ],
        after: &[
            "Then sign in as you did before. It has the old name, people, jobs and files.",
            "Turn the assistant, the board and the build tools on again under Secrets if you used them: a backup does not hold that.",
            "What was made after the last backup is not there.",
            "With several boxes, first accept the new one on the Cluster page, then press Restore a box onto it there. It takes the old box's place.",
        ],
    }
    Update {
        slug: "update", title: "Update, and go back", open: false, at: Some(("/updates", "Open Updates")),
        does: Some(("POST", "/updates/install")),
        lead: "Nothing is installed by itself. Only an Owner can do this.",
        steps: &[
            "Open Updates and press Look now.",
            "If a new version is ready, press the Install button.",
            "Leave the box switched on. It restarts, which takes a few minutes. Then sign in again.",
        ],
        after: &[
            "If the new version is not healthy, the box goes back by itself.",
            "With several boxes, Update every box does them one at a time.",
            "If the page does not know of a newer version, check the internet and the clock.",
            "To go back yourself, press Go back under Versions on this box. Read what is listed under Lost, then press Go back.",
        ],
    }
    Code {
        slug: "recovery-code", title: "The recovery code", open: false, at: Some(("/users", "Open Users")),
        does: Some(("POST", "/users/recovery-code")),
        lead: "24 words that open the box when nothing else does. Nobody else has them. Without them, a broken box or a forgotten password can mean your files are lost.",
        steps: &[
            "Open Users.",
            "Press Make a new code. The old one no longer opens this box.",
            "Write the words on paper, in their order.",
            "Press I have written it down.",
        ],
        after: &[
            "Backups made before the new code still open only with the old one. Keep the old paper until a backup has been made with the new code: press Back up now.",
            "Keep the paper away from the box, where only Owners can reach it.",
            "If the first page says the code was used and it was not you, change your password and make a new code.",
        ],
    }
    AddBox {
        slug: "add-a-box", title: "Add a box", open: false, at: None,
        does: Some(("POST", "/cluster/accept")),
        lead: "Several boxes work together and share one address. Only an Owner can do this.",
        steps: &[
            "Get a pipeOS stick for the new machine from whoever looks after your boxes.",
            "Put the stick in, plug the machine into the same network and switch it on.",
            "Wait for A new box is waiting, on your box's first page, or on the Cluster page if you have several.",
            "Compare the six digits with the new box's own screen.",
            "Press Accept it.",
        ],
        after: &[
            "The new box has no people yet. Under Users, press Copy to every box for those who should sign in there. For someone copied before, use Copy someone to chosen boxes.",
            "Then sign in on the new box and make its own recovery code under Users. Until then it cannot be backed up, and nothing opens its files if its machine breaks.",
            "Each box keeps its own jobs and files.",
        ],
    }
    BoxDown {
        slug: "a-box-is-down", title: "A box is down", open: true, at: Some(("/cluster", "Open Cluster")),
        does: Some(("GET", "/cluster")),
        lead: "Its jobs do not run until it is back. The Cluster page lists them.",
        steps: &[
            "Check that the box has power and is switched on.",
            "Check that its network cable is in.",
            "Switch it off, wait ten seconds, switch it on. Wait five minutes.",
            "If it is still away, call whoever looks after your boxes.",
        ],
        after: &[
            "If the machine is broken, its disk can go into another machine. That one then asks for the recovery code.",
            "Or use a new box and its backup: see Bring a box back.",
            "An Owner takes it out on the Cluster page, only if it will not return.",
            "If a box says it needs somebody, press Open next to it and sign in there.",
        ],
    }
    Locked {
        slug: "locked", title: "A box says it is locked", open: true, at: None,
        does: Some(("POST", "/users/recovery-code")),
        lead: "Your files are still there, and nobody can read them. It happens when the disk is in another machine, or the machine's security chip was cleared.",
        steps: &[
            "Find the paper with the 24 words of this box's recovery code.",
            "Type them on the locked page, in their order.",
            "Press Open. The box restarts, and is back in about a minute.",
        ],
        after: &[
            "After this it opens by itself on this machine, and no longer on the one it came from.",
            "If the disk was not meant to move, put it back in its own machine.",
            "Without the code, the files cannot be opened. A backup opens with the code the box had when it was made.",
        ],
    }
    Trust {
        slug: "trust", title: "Trust the box in a browser", open: false, at: Some(("/trust", "Stop the browser's warning")),
        does: Some(("GET", "/trust")),
        lead: "A browser warns you the first time, because it has not met this box. Do this once on each computer and phone.",
        steps: &[
            "On the sign-in page, press Stop the browser's warning on this device.",
            "Press Get the file.",
            "Follow the steps shown for your kind of device.",
            "Close the browser and open the box again by its name, not by a number.",
        ],
        after: &["The warning comes back if a box is taken out of your cluster. Then do this again."],
    }
    Read {
        slug: "results", title: "Read a result", open: false, at: Some(("/results", "Open Results")),
        does: Some(("GET", "/results")),
        lead: "Everybody on the box can read what a job made, once it is approved.",
        steps: &[
            "Open Results.",
            "Find the job. Its newest result is first.",
            "Press Open next to a file.",
        ],
        after: &["If what you look for is not there, it may wait for approval. Ask a Reviewer or an Owner."],
    }
    Password {
        slug: "password", title: "Change your password", open: false, at: Some(("/me", "Open your page")),
        does: Some(("POST", "/me/password")),
        lead: "Everybody does this for themselves. An Owner cannot see your password or set it.",
        steps: &[
            "Press your name, at the bottom of the menu.",
            "Type the password you have now, and a new one of 12 characters or more.",
            "Press Change it.",
        ],
        after: &[
            "If you use several boxes, ask an Owner to press Copy again next to your name.",
            "To leave the box on a shared computer, press Sign out on the same page.",
        ],
    }
    Tools {
        slug: "programs", title: "Programs on the box", open: false, at: None,
        does: Some(("POST", "/jobs/save")),
        lead: "Jobs can use these programs. You do not need them for the pages. Whoever writes a job may ask which there are.",
        steps: &[],
        after: &[],
    }
    // ---- what only a warning leads to
    SignIn {
        slug: "sign-in", title: "You cannot sign in", open: true, at: None,
        does: None,
        lead: "Check your name and password. Capital letters count in a password.",
        steps: &[
            "After several wrong passwords the box makes you wait. The page says how long.",
            "Ask an Owner to remove your name and add you again.",
            "An Owner who forgot theirs presses Use the recovery code, types their name, the 24 words and a new password, then presses Change my password.",
        ],
        after: &["In a cluster, your name may be on another box. The sign-in page lists the others."],
    }
    Keys {
        slug: "keys", title: "A key is missing", open: false, at: Some(("/secrets", "Open Secrets")),
        does: None,
        lead: "A key is like a password that a job uses at another service. Only an Owner can type it in.",
        steps: &[
            "Get the key from that service, or from whoever set the job up.",
            "Open Secrets.",
            "Put it under its name and press Keep, or Replace.",
            "Open the job under Jobs, tick Hand it the key, and press Save under it.",
        ],
        after: &[
            "The box never shows a key again.",
            "If turning something on did not work, check that the box can reach the internet and try again.",
            "A device of yours that wrote privately to the box for the first time waits on the same page. Compare its code with the one pipe id shows on the device, then say yes or no.",
        ],
    }
    Clock {
        slug: "clock", title: "The clock is wrong", open: false, at: Some(("/updates", "Open Updates")),
        does: None,
        lead: "Jobs run at the wrong time, and the list of versions may be refused.",
        steps: &[
            "Check that the clock of your own computer is right.",
            "Open Updates.",
            "Under The clock, an Owner presses Set it from this device.",
        ],
        after: &["The button is there only when the box itself finds its clock wrong. If there is none, check the job's time and time zone.", "If it is wrong again after a restart, tell whoever looks after the box."],
    }
    FullDisk {
        slug: "full-disk", title: "The disk is full", open: false, at: Some(("/files", "Open Files")),
        does: None,
        lead: "There is little room left, and jobs may stop working.",
        steps: &[
            "Open Results and press Choose next to Clear old results.",
            "Press Clear for what you do not need. It is gone for good.",
            "Under Jobs, remove jobs nobody needs. What they published stays until you clear it under Results.",
        ],
        after: &[
            "Deleting an office file does not make room at once: it stays in the Bin for 30 days.",
        ],
    }
    JobFailed {
        slug: "job-did-not-work", title: "A job did not work", open: false, at: Some(("/jobs", "Open Jobs")),
        does: None,
        lead: "Only an Owner can put it right.",
        steps: &[
            "Open Jobs, then Open next to the job.",
            "Read Recent runs and What it last printed. They say why.",
            "If it was stopped from reaching a site, press Allow on the first page, if the job should use that site.",
            "Press Run now to try again.",
        ],
        after: &["If it fails again, send those lines to whoever wrote the job."],
    }
    NeedsYou {
        slug: "box-needs-you", title: "The box says it needs you", open: false, at: Some(("/", "Open Home")),
        does: None,
        lead: "A check of the box itself did not pass. The line under Health says which and why, to an Owner.",
        steps: &[
            "Write that line down.",
            "Switch the box off, wait ten seconds, switch it on. Wait five minutes.",
            "Open the first page again.",
            "If it still says so, send the line to whoever looks after the box.",
        ],
        after: &["If an update was just installed, see Updates: you can go back."],
    }
    Rejected {
        slug: "new-version-failed", title: "An update did not work", open: false, at: Some(("/updates", "Open Updates")),
        does: None,
        lead: "The box is still on a version that works. Your people and files are still here.",
        steps: &[
            "Open Updates and read why under Versions on this box.",
            "Carry on working. Nothing needs to be done now.",
            "Try again when a newer version is ready.",
        ],
        after: &[
            "If an update did not start at all, check that the box can reach the internet, then try once more.",
            "If it keeps failing, tell whoever looks after the box.",
        ],
    }
    Waiting {
        slug: "update-waits", title: "An update waits", open: false, at: Some(("/updates", "Open Updates")),
        does: None,
        lead: "The box waits while another box is updating or not well, so that they are not all away at once.",
        steps: &[
            "Do nothing: it updates by itself when that is over.",
            "To see which box it waits for, read the Updates page.",
        ],
        after: &["An Owner can press Update this box anyway, or Do not update now."],
    }
    TakenOut {
        slug: "box-taken-out", title: "A box was taken out", open: false, at: Some(("/cluster/removed", "Open Taken out")),
        does: None,
        lead: "Whoever has that box may be able to read what was copied to it.",
        steps: &[
            "Press See them on the first page.",
            "Each person listed changes their password on the page with their name. Or remove them under Users and add them again.",
            "For each key listed, make a new one where it came from, end the old one, and type the new one in under Secrets.",
            "Press the button with that box's name and is done.",
        ],
        after: &["If the page says the list may not be whole, read it again when every box answers."],
    }
    ByItself {
        slug: "out-of-the-cluster", title: "This box was taken out", open: false, at: None,
        does: None,
        lead: "An Owner took this box out of the cluster, or another box took its place. It works by itself now.",
        steps: &[
            "Ask the other Owner whether another box took its place.",
            "If one did, switch this box off. Both would run the same jobs.",
            "If none did, press Understood on the first page and carry on.",
        ],
        after: &["Its files are still on it. Do not give the box or its disk away: no page here erases them. Ask whoever looks after your boxes."],
    }
    Plain {
        slug: "not-encrypted", title: "Files are not encrypted", open: false, at: Some(("/backup", "Open Backup")),
        does: None,
        lead: "Whoever takes this box's disk can read what is on it.",
        steps: &[
            "Keep the box in a locked room until this is put right.",
            "Make a backup to a USB drive.",
            "Get a new pipeOS stick from whoever looks after the box.",
            "Start from the new stick and use Bring a box back.",
        ],
        after: &[],
    }
    Measure {
        slug: "measurement", title: "A measurement looks wrong", open: false, at: Some(("/cluster", "Open Cluster")),
        does: None,
        lead: "A measurement only tries how the boxes work together. It changes nothing of yours.",
        steps: &[
            "If it says the box had other work, press Measure again when the boxes are quiet.",
            "If it says Wrong, press Measure once more.",
            "If it is wrong again, tell whoever looks after your boxes which box it was.",
        ],
        after: &[],
    }
    NotReady {
        slug: "not-ready", title: "The box is not ready", open: true, at: None,
        does: None,
        lead: "It has started and cannot show its pages yet.",
        steps: &[
            "Wait five minutes. The page looks again by itself.",
            "Switch the box off, wait ten seconds, switch it on.",
            "If it still says so, write down what it waits for and the serial number, and call whoever looks after the box.",
        ],
        after: &["Do not take the box's disk out while the box is on."],
    }
    Refused {
        slug: "did-not-work", title: "Something did not work", open: true, at: None,
        does: None,
        lead: "The line on the page says what the box could not do. Nothing was changed unless it says so.",
        steps: &[
            "Read the line. It often says what to do.",
            "Go back, check what you typed, and try once more.",
            "If it says your role does not open that, ask an Owner.",
            "If it says to wait, wait a minute.",
            "If it is about the box's name, open pipeos.local.",
        ],
        after: &["If it happens again, write the line down and send it to whoever looks after the box."],
    }
}

macro_rules! warnings {
    ($($name:ident: $said:literal => $topic:ident,)*) => {
        /// Every warning and error that has a page: what it says, in short,
        /// and which page says what to do.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Warning {
            $($name,)*
        }

        impl Warning {
            pub const ALL: &[Warning] = &[$(Warning::$name,)*];

            pub fn about(self) -> (&'static str, Topic) {
                match self {
                    $(Warning::$name => ($said, Topic::$topic),)*
                }
            }
        }
    };
}

warnings! {
    BoxNeedsYou: "This box needs you" => NeedsYou,
    ClockWrong: "The clock is wrong" => Clock,
    CodeUsed: "The recovery code was used" => Code,
    CodeNotConfirmed: "Nobody has confirmed the recovery code" => Code,
    NoCodeForFiles: "No recovery code opens this box's files" => Code,
    NotEncrypted: "Files on the box's disk are not encrypted" => Plain,
    NeverBackedUp: "This box has never been backed up" => Backup,
    BackupFailed: "The last backup did not work" => Backup,
    BackupRefused: "A backup could not be made" => Backup,
    BackupTimeRefused: "The time of the backup was not saved" => Backup,
    SiteRefused: "A job was stopped from reaching a site" => JobFailed,
    KeyMissing: "A job waits for a key" => Keys,
    KeyRefused: "A key or a program could not be set" => Keys,
    DeviceWaits: "A new device wrote to this box" => Keys,
    JobFailed: "A job did not work" => JobFailed,
    JobRefused: "A job could not be saved or run" => AddJob,
    DiskFull: "The disk is full or nearly full" => FullDisk,
    VersionRejected: "A version was rejected" => Rejected,
    UpdateFailed: "An update did not work" => Rejected,
    VersionUnknown: "Whether there is a newer version is not known" => Update,
    UpdateWaits: "An update waits" => Waiting,
    BoxTakenOut: "A box was taken out" => TakenOut,
    WasTakenOut: "This box was taken out of its cluster" => ByItself,
    BoxSilent: "A box is not answering" => BoxDown,
    ClusterNeeds: "The cluster needs somebody" => BoxDown,
    ClusterRefused: "A change to the cluster did not work" => Refused,
    MeasureWrong: "A measurement is wrong or was disturbed" => Measure,
    ResultRefused: "A result could not be approved, rejected or cleared" => Review,
    RequestRefused: "A request could not be sent or answered" => Ask,
    FileRefused: "A file could not be put, deleted or put back" => Files,
    UsersRefused: "A change to people did not work" => People,
    SignInRefused: "You could not sign in or change your password" => SignIn,
    SetupRefused: "Setup did not go on" => Setup,
    BringBackRefused: "The box could not be brought back" => BringBack,
    Locked: "A box says it is locked" => Locked,
    NotReady: "The box is not ready" => NotReady,
    Refused: "That did not work" => Refused,
}

/// The tasks, which the list begins with: the first of [`Topic::ALL`].
const TASKS: usize = 17;

fn address(topic: Topic) -> String {
    format!("{ONE}?page={}", topic.text().slug)
}

/// The link a warning has.
pub fn link(warning: Warning) -> String {
    let to = address(warning.about().1);
    what_to_do(&to)
}

/// The same on a line of its own, under a verdict.
pub fn line(warning: Warning) -> String {
    what_to_do_line(&link(warning))
}

fn asked_for(asked: &Asked) -> Option<Topic> {
    let slug = asked.typed("page");
    Topic::ALL.iter().copied().find(|topic| topic.text().slug == slug)
}

/// The box's programs, a list for each of the toolbox's kinds.
fn programs() -> String {
    let mut out = String::new();
    let (mut kind, mut names) = ("", Vec::new());
    let mut close = |kind: &str, names: &mut Vec<&str>| {
        if !names.is_empty() {
            out += &named_paragraph(kind, &names.join(", "));
            names.clear();
        }
    };
    // the file begins with what it is for, then a blank line
    for line in TOOLBOX.lines().skip_while(|line| !line.is_empty()) {
        if let Some(next) = line.strip_prefix("# ") {
            close(kind, &mut names);
            kind = next;
        } else if let Some(name) = line.split_whitespace().next() {
            names.push(name);
        }
    }
    close(kind, &mut names);
    out
}

/// What is on the page of `topic`, without its title.
fn body(topic: Topic) -> String {
    let text = topic.text();
    let mut out = paragraph(text.lead);
    if !text.steps.is_empty() {
        out += &steps(text.steps);
    }
    for more in text.after {
        out += &paragraph(more);
    }
    if topic == Topic::Tools {
        out += &programs();
    }
    manual(&out)
}

/// The tasks that someone with this role can do.
fn tasks_of(role: Role) -> impl Iterator<Item = Topic> {
    Topic::ALL[..TASKS].iter().copied().filter(move |topic| {
        let may = |(method, path)| super::routes::who_may(method, path).includes(Some(role));
        topic.text().does.is_some_and(may)
    })
}

/// One role's handout: its tasks, with no menu and nothing to press.
pub(super) fn handout(asked: &Asked, box_name: &str) -> Answer {
    let named = asked.typed("role");
    let Some(&(_, said, role)) = HANDOUTS.iter().find(|(name, ..)| *name == named) else {
        return sorry(404, "There is no such page.");
    };
    let title = format!("{said} of {box_name}");
    // what the role is, in the words of the page about adding a person
    let begins = format!("{role:?}:");
    let is = Topic::People.text().after.iter().find(|line| line.starts_with(&begins));
    let tasks: String = tasks_of(role)
        .map(|topic| sheet_task(topic.text().title, &body(topic)))
        .collect();
    let on_screen = format!(
        "To put this on paper, use Print in your browser. {}",
        text_link(INDEX, "All help")
    );
    let page =
        on_screen_only(&on_screen) + &heading_of_page(&title) + &paragraph(is.copied().unwrap_or_default()) + &tasks;
    Answer::page(200, paper(&title, &page))
}

/// A page for someone who is not signed in, if they may read it.
pub fn without_signing_in(asked: &Asked) -> Option<Answer> {
    if asked.method != "GET" || asked.path != ONE {
        return None;
    }
    let topic = asked_for(asked)?;
    let text = topic.text();
    if !text.open {
        return None;
    }
    let body =
        heading_of_page(text.title) + &body(topic) + &buttons(&link_button(Look::Soft, "/", "Back to the first page"));
    Some(Answer::page(200, alone(text.title, None, &body)))
}

impl Web {
    /// The list of pages.
    pub(super) fn help(&self, who: &Account) -> Answer {
        let rows = |topics: &[Topic]| -> String {
            let row = |topic: &Topic| page_link(&icon("help", ""), topic.text().title, &address(*topic));
            topics.iter().map(row).collect()
        };
        let warnings: String = Warning::ALL
            .iter()
            .map(|warning| {
                let (said, topic) = warning.about();
                page_link(&icon("no", ""), said, &address(topic))
            })
            .collect();
        let sheets: String = HANDOUTS
            .iter()
            .map(|(name, said, _)| page_link(&icon("file", ""), said, &format!("{PRINT}?role={name}")))
            .collect();
        let body = group("How to", &rows(&Topic::ALL[..TASKS]), "")
            + &group(
                "Print",
                &sheets,
                "One handout for each role, with the tasks that role can do.",
            )
            + &group("When the box warns you", &warnings, "");
        Answer::page(200, self.page(who, INDEX, "Help", &body))
    }

    /// One page, for someone who is signed in or for anyone who may read it.
    pub(super) fn help_page(&self, asked: &Asked, who: Option<&Account>) -> Answer {
        let Some(topic) = asked_for(asked) else {
            return sorry(404, "There is no such page.");
        };
        let Some(who) = who else {
            return without_signing_in(asked).unwrap_or_else(|| Answer::go_to("/sign-in"));
        };
        let text = topic.text();
        let mut page = body(topic);
        // the way to where it is done, for whoever may open that
        if let Some((path, name)) = text.at
            && super::routes::who_may("GET", path).includes(Some(who.role))
            && (path != "/cluster" || self.boxes.in_a_cluster())
        {
            page += &buttons(&link_button(Look::Soft, path, name));
        }
        page += &buttons(&link_button(Look::Flat, INDEX, "All help"));
        Answer::page(200, self.page(who, INDEX, text.title, &page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::web::routes;

    #[test]
    fn each_page_is_one_screen_of_plain_words() {
        for &topic in Topic::ALL {
            let text = topic.text();
            let all = [&[text.lead][..], text.steps, text.after].concat().join(" ");
            let words = all.split_whitespace().count();
            assert!(words <= 160, "{}: {words} words", text.title);
            assert!(
                !all.contains("pipeos ") && !all.contains('$'),
                "{}: a command",
                text.title
            );
        }
        let mut slugs: Vec<_> = Topic::ALL.iter().map(|topic| topic.text().slug).collect();
        slugs.sort_unstable();
        slugs.dedup();
        assert_eq!(slugs.len(), Topic::ALL.len());
        assert_eq!(Topic::ALL[TASKS], Topic::SignIn, "the tasks come first");
        // one that names nothing, or nothing that is listed, is in no handout
        // or in the Owner's alone without anybody having said so
        for topic in &Topic::ALL[..TASKS] {
            let listed = |(method, path)| routes::TABLE.iter().any(|line| line.0 == method && line.1 == path);
            assert!(topic.text().does.is_some_and(listed), "{topic:?}");
        }
        assert!(programs().contains("github-cli"));
    }

    #[test]
    fn a_warning_shown_before_signing_in_leads_to_a_page_that_opens_then() {
        for warning in [
            Warning::SignInRefused,
            Warning::SetupRefused,
            Warning::BringBackRefused,
            Warning::Locked,
            Warning::NotReady,
            Warning::Refused,
            Warning::BoxSilent,
        ] {
            assert!(warning.about().1.text().open, "{warning:?}");
        }
    }
}
