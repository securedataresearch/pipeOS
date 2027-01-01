//! The table of what each role may open and do (#391).
//!
//! A path that is not in it is the Owner's alone, so a page somebody adds
//! and forgets to list here is closed, not open.

use door::Role;

/// Who may ask for a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    /// Anyone on the network. What such a path does, it limits by itself.
    Anyone,
    /// Anyone who is signed in.
    Viewer,
    /// Whoever looks at results before others do: a Reviewer or an Owner.
    Reviewer,
    /// An Owner.
    Owner,
}

use Who::{Anyone, Owner, Reviewer, Viewer};

/// Every path there is.
pub const TABLE: &[(&str, &str, Who)] = &[
    ("GET", "/box.css", Anyone),
    ("GET", "/box.js", Anyone),
    ("GET", "/cantarell-400.woff2", Anyone),
    ("GET", "/cantarell-700.woff2", Anyone),
    // a box nobody has claimed yet, and nothing else
    ("GET", "/setup", Anyone),
    ("GET", "/setup/you", Anyone),
    ("POST", "/setup/name", Anyone),
    ("POST", "/setup/you", Anyone),
    // a box whose data volume did not open, and nothing else (#439)
    ("POST", "/volume/open", Anyone),
    ("GET", "/setup/back", Anyone),
    ("POST", "/setup/back", Anyone),
    // the authority every browser is sent anyway, as a file (#428)
    ("GET", "/ready", Anyone),
    ("GET", "/trust", Anyone),
    ("GET", "/trust/pipeos-authority.crt", Anyone),
    ("GET", "/sign-in", Anyone),
    ("POST", "/sign-in", Anyone),
    ("GET", "/recover", Anyone),
    ("POST", "/recover", Anyone),
    ("GET", "/", Viewer),
    // what a person has seen of the notices is their own
    ("GET", "/notices", Viewer),
    ("POST", "/notices/seen", Viewer),
    ("GET", "/help", Viewer),
    // some pages say what to do about what is shown before anyone signs in
    ("GET", "/help/one", Anyone),
    // the manual again, for paper (#422)
    ("GET", "/help/print", Viewer),
    ("GET", "/cluster", Viewer),
    ("GET", "/cluster/now", Viewer),
    ("POST", "/cluster/accept", Owner),
    ("POST", "/cluster/rename", Owner),
    ("POST", "/cluster/remove", Owner),
    ("GET", "/cluster/removed", Owner),
    ("POST", "/cluster/removed/done", Owner),
    ("POST", "/cluster/left", Owner),
    ("POST", "/cluster/start-others", Owner),
    ("POST", "/cluster/power", Owner),
    ("POST", "/cluster/pass", Owner),
    ("POST", "/cluster/team", Owner),
    ("POST", "/team/ask", Owner),
    ("POST", "/cluster/role", Owner),
    ("POST", "/cluster/count", Owner),
    ("POST", "/cluster/count/stop", Owner),
    ("GET", "/jobs", Owner),
    ("GET", "/jobs/one", Owner),
    ("POST", "/jobs/save", Owner),
    ("POST", "/jobs/run", Owner),
    ("POST", "/jobs/trust", Owner),
    ("POST", "/jobs/to-files", Owner),
    ("POST", "/jobs/allow", Owner),
    ("POST", "/jobs/not-now", Owner),
    ("POST", "/jobs/forget", Owner),
    ("POST", "/jobs/remove", Owner),
    ("GET", "/jobs/write", Owner),
    ("POST", "/jobs/write", Owner),
    ("GET", "/jobs/draft", Owner),
    ("GET", "/jobs/draft/now", Owner),
    ("GET", "/jobs/draft/file", Owner),
    ("POST", "/jobs/draft/send", Owner),
    ("POST", "/jobs/draft/allow", Owner),
    ("POST", "/jobs/draft/add", Owner),
    ("POST", "/jobs/draft/drop", Owner),
    ("GET", "/requests", Reviewer),
    ("POST", "/requests/ask", Reviewer),
    ("POST", "/requests/answer", Owner),
    ("GET", "/results", Viewer),
    ("GET", "/results/file", Viewer),
    ("GET", "/results/waiting", Reviewer),
    ("POST", "/results/approve", Reviewer),
    ("POST", "/results/reject", Reviewer),
    ("GET", "/results/old", Owner),
    ("POST", "/results/clear", Owner),
    ("GET", "/files", Viewer),
    ("GET", "/files/one", Reviewer),
    ("POST", "/files/put", Reviewer),
    ("POST", "/files/delete", Reviewer),
    ("POST", "/files/back", Reviewer),
    ("POST", "/jobs/kept", Owner),
    ("GET", "/secrets", Owner),
    ("GET", "/usage", Owner),
    ("POST", "/secrets/keep", Owner),
    ("POST", "/secrets/forget", Owner),
    ("POST", "/secrets/pipe", Owner),
    ("POST", "/secrets/assistant", Owner),
    ("POST", "/secrets/assistant/off", Owner),
    ("POST", "/secrets/board", Owner),
    ("POST", "/secrets/board/off", Owner),
    ("POST", "/secrets/tools", Owner),
    ("POST", "/secrets/tools/off", Owner),
    ("POST", "/secrets/remote", Owner),
    ("POST", "/secrets/remote/off", Owner),
    ("POST", "/secrets/resident", Owner),
    ("POST", "/secrets/resident/off", Owner),
    ("POST", "/secrets/device", Owner),
    ("GET", "/backup", Owner),
    ("POST", "/backup/now", Owner),
    ("POST", "/backup/time", Owner),
    ("GET", "/leaving", Viewer),
    ("GET", "/updates", Viewer),
    ("GET", "/updates/back", Owner),
    ("POST", "/updates/back", Owner),
    ("GET", "/updates/back-everywhere", Owner),
    ("POST", "/updates/back-everywhere", Owner),
    ("POST", "/updates/clock", Owner),
    ("GET", "/updates/now", Viewer),
    ("POST", "/updates/look", Owner),
    ("POST", "/updates/install", Owner),
    ("POST", "/updates/everywhere", Owner),
    ("POST", "/updates/anyway", Owner),
    ("POST", "/updates/not-now", Owner),
    ("GET", "/me", Viewer),
    ("POST", "/me/password", Viewer),
    ("POST", "/sign-out", Viewer),
    ("GET", "/setup/done", Owner),
    ("POST", "/recovery-code/kept", Owner),
    ("GET", "/users", Owner),
    ("POST", "/users/add", Owner),
    ("POST", "/users/role", Owner),
    ("POST", "/users/remove", Owner),
    ("POST", "/users/copy", Owner),
    ("POST", "/users/uncopy", Owner),
    ("POST", "/users/recovery-code", Owner),
];

/// Who may ask for this.
pub fn who_may(method: &str, path: &str) -> Who {
    let listed = TABLE.iter().find(|line| line.0 == method && line.1 == path);
    listed.map_or(Owner, |line| line.2)
}

impl Who {
    /// Whether someone with this role, or with none, is among them.
    pub fn includes(self, role: Option<Role>) -> bool {
        match self {
            Who::Anyone => true,
            Who::Viewer => role.is_some(),
            Who::Reviewer => matches!(role, Some(Role::Owner | Role::Reviewer)),
            Who::Owner => role == Some(Role::Owner),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_listed_is_the_owners_alone() {
        let who = who_may("POST", "/something/new");
        assert!(who.includes(Some(Role::Owner)));
        for role in [None, Some(Role::Viewer), Some(Role::Reviewer)] {
            assert!(!who.includes(role));
        }
        assert!(
            !who_may("POST", "/").includes(Some(Role::Viewer)),
            "listed for GET only"
        );
    }
}
