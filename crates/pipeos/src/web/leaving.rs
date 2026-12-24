//! "What leaves this box" (#397): every site this box reaches beyond the
//! office's network, by itself and for its jobs, on one page. In a cluster
//! it also says what the other boxes are shown (#429).

use std::collections::BTreeMap;
use std::fs;

use door::{Account, Decided, Decision, Role, in_the_office};

use super::Web;
use super::html::{esc, group, icon, row};
use super::http::Answer;

/// What each service sends, as `image/outside` says it.
const OUTSIDE: &str = include_str!("../../../../image/outside");

/// The sites the box reaches by itself: each with what for.
fn own_sites() -> Vec<(&'static str, &'static str)> {
    OUTSIDE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| line.split_once(' ')?.1.split_once(' '))
        .collect()
}

/// Who allowed what a job may reach now, as `decisions` has it: each site
/// with whoever said yes to it last, and the older protection under no site.
fn allowed_by(decisions: &str, job: &str) -> BTreeMap<String, String> {
    let mut by = BTreeMap::new();
    let lines = decisions
        .lines()
        .filter_map(|line| serde_json::from_str::<Decision>(line).ok());
    for line in lines.filter(|line| line.job == job) {
        match (line.did, line.sites) {
            (Decided::Sites, Some(sites)) => {
                by.retain(|site: &String, _| site.is_empty() || sites.contains(site));
                for site in sites {
                    by.entry(site).or_insert_with(|| line.by.clone());
                }
            }
            (Decided::Tls12Allowed, _) => {
                by.insert(String::new(), line.by);
            }
            _ => {}
        }
    }
    by
}

/// What another box of the cluster may read of this one, and no more
/// (`docs/cluster.md` sections 5 and 6).
fn to_other_boxes() -> String {
    let rows: String = [
        (
            "boxes",
            "This box itself",
            "Its name and role, its version, whether it is working or updating, and whether it answers to pipeos.local.",
        ),
        (
            "boxes",
            "The cluster",
            "Which boxes are in it, and the key they all hold to answer to pipeos.local.",
        ),
        (
            "clock",
            "Jobs",
            "The name of each job, when it runs next, and whether it is running. Not what it does or what it wrote.",
        ),
        ("file", "Results that wait for approval", "Which job, and when it ran. Not the result."),
        ("no", "Notices", "A short sentence each, such as that a job did not work. Not why."),
        ("file", "Files", "The name and size of each file. Never what is in it."),
        (
            "person",
            "Who the Owners are",
            "Their names, so that only they are told of this box’s jobs while it is off.",
        ),
        (
            "boxes",
            "Help with a measurement",
            "When the cluster is measured, this box works out part of a sum and says what it found. Nothing of the office’s is in it.",
        ),
    ]
    .into_iter()
    .map(|(picture, name, what)| row(&icon(picture, ""), name, what, ""))
    .collect();
    group(
        "Shown to the other boxes",
        &rows,
        "Only the boxes in this cluster are shown this, on the office’s network. Somebody signed in on another box sees of it what their account here allows. Passwords and the keys on the Secrets page are not part of it: an account or a key goes to another box only when an Owner sends it.",
    )
}

impl Web {
    pub(super) fn leaving(&self, who: &Account) -> Result<Answer, String> {
        let (leaves, jobs_reach) = self.what_leaves("This box", who.role == Role::Owner)?;
        let mut today = row(
            &icon("key", ""),
            "The certificate of these pages",
            "Browsers accept no newer kind. One day somebody could pass as this box to a browser. What was sent before stays unreadable.",
            "",
        );
        today += &row(
            &icon("world", ""),
            if jobs_reach {
                "GitHub, and the sites that jobs reach"
            } else {
                "GitHub"
            },
            "Their servers choose how a connection is protected. The list of versions is public, and is accepted only with both of its signatures.",
            "",
        );
        let body = leaves
            + &group(
                "Protected as things are today",
                &today,
                "Everything else is also protected against computers that do not exist yet.",
            );
        Ok(Answer::page(
            200,
            self.page(who, "/leaving", "What leaves this box", &body),
        ))
    }

    /// Everything that leaves the box, for this page and for the last screen
    /// of setup, so that the two cannot differ. `own_title` is over what the
    /// box sends by itself; `stop` gives each job's site the button that
    /// takes it back. Also whether any job reaches a site.
    pub(super) fn what_leaves(&self, own_title: &str, stop: bool) -> Result<(String, bool), String> {
        let (jobs, folder) = self.the_jobs()?;
        let decisions = fs::read_to_string(folder.join("decisions")).unwrap_or_default();
        let own: String = own_sites()
            .into_iter()
            .map(|(site, what)| row(&icon("world", ""), site, what, ""))
            .chain(crate::update::SITES.iter().map(|site| {
                let what = "Asked for a new version when an Owner presses Install on the Updates page. Nothing about this box is sent.";
                row(&icon("world", ""), site, what, "")
            }))
            .collect();
        let reaching: Vec<_> = jobs.iter().filter(|job| !job.egress.hosts.is_empty()).collect();
        let of_jobs: String = reaching
            .iter()
            .map(|job| {
                let by = allowed_by(&decisions, &job.name);
                let one = |site: &str, name: &str, reach: &str| {
                    let mut second = format!("{} may reach {reach}", job.name);
                    if let Some(by) = by.get(site) {
                        second += &format!(", allowed by {by}");
                    }
                    let end = if stop {
                        format!(
                            r#"<form method="post" action="/jobs/forget"><input type="hidden" name="back" value="/leaving"><input type="hidden" name="job" value="{}"><input type="hidden" name="site" value="{}"><button class="btn">Stop</button></form>"#,
                            esc(&job.name),
                            esc(site)
                        )
                    } else {
                        String::new()
                    };
                    row(&icon("world", ""), name, &second, &end)
                };
                let mut rows: String = job
                    .egress
                    .hosts
                    .iter()
                    .map(|site| {
                        let reach = if in_the_office(site) {
                            "it, in this office"
                        } else {
                            "it"
                        };
                        one(site, site, reach)
                    })
                    .collect();
                if job.egress.allow_tls12 {
                    rows += &one("", "Sites that protect what is sent in an older way", "them");
                }
                rows
            })
            .collect();
        let of_jobs = if reaching.is_empty() {
            group(
                "Jobs",
                &row(&icon("yes", "ok"), "No job may reach the network", "", ""),
                "A job reaches a site only after an Owner allowed that site for it.",
            )
        } else {
            group(
                "Jobs",
                &of_jobs,
                if stop {
                    "A job reaches only the sites an Owner allowed for it. What it sends anywhere else is dropped. An Owner takes a site back with Stop."
                } else {
                    "A job reaches only the sites an Owner allowed for it. What it sends anywhere else is dropped."
                },
            )
        };
        let ask = |request: &door::Request, limit| self.door.ask_within(request, limit);
        let fetched = |program: door::Program, title: &str, hint: &str| match crate::fetched::state(&ask, program) {
            Ok((Some(version), _)) => {
                let rows: String = crate::fetched::sites(program)
                    .iter()
                    .map(|site| {
                        row(
                            &icon("world", ""),
                            site,
                            &format!(
                                "Asked for the {}'s program, {} {version}, when an Owner turns it on. Nothing about this box is sent.",
                                program.folder(),
                                program.called()
                            ),
                            "",
                        )
                    })
                    .collect();
                group(title, &rows, hint)
            }
            _ => String::new(),
        };
        let assistant = fetched(
            door::Program::Claude,
            "The assistant",
            "A job that runs the assistant gives it what the job was given. It can send that to the sites the job may reach, listed below, and could be tricked into doing so.",
        ) + &fetched(
            door::Program::Pipe,
            "The board",
            "What a job posts on the board goes to pipe's servers, and only if an Owner allowed the job to reach them: they are among the job's sites below.",
        );
        let tools = match crate::fetched::tools(&ask) {
            Ok((true, _, from)) => {
                let rows: String = crate::fetched::tools_sites(&from)
                    .into_iter()
                    .map(|site| {
                        let what =
                            "Asked for the build tools when an Owner turns them on. Nothing about this box is sent.";
                        row(&icon("world", ""), site, what, "")
                    })
                    .collect();
                group(
                    "Build tools",
                    &rows,
                    "Each file is taken only if it is the one this version of pipeOS names.",
                )
            }
            _ => String::new(),
        };
        let leaves = group(
            own_title,
            &own,
            "Nothing else that this box starts sends anything beyond the office's network.",
        ) + &if self.boxes.in_a_cluster() {
            to_other_boxes()
        } else {
            String::new()
        } + &assistant
            + &self.writing_leaves(stop)?
            + &tools
            + &of_jobs;
        Ok((leaves, !reaching.is_empty()))
    }
}

impl Web {
    /// What writing a job sends to Claude (#387). With the files' names, for
    /// an Owner, of the one there is. Nothing with the assistant off.
    fn writing_leaves(&self, owner: bool) -> Result<String, String> {
        let (true, draft) = self.the_draft()? else {
            return Ok(String::new());
        };
        let mut rows = row(
            &icon("world", ""),
            "api.anthropic.com",
            "When an Owner asks the assistant to write a job: what they typed, the names of the box's programs and \
             the office's files they ticked. When asked to look at a job that failed: its script, why it failed \
             and what it printed.",
            "",
        );
        if let Some(draft) = draft.filter(|_| owner) {
            let when = if draft.sent {
                "were sent"
            } else {
                "are sent when an Owner presses Send"
            };
            let what = if draft.fix {
                "its script, why it failed and what it printed".to_string()
            } else if draft.files.is_empty() {
                "what was typed, and no file".to_string()
            } else {
                format!("what was typed, and {}", draft.files.join(", "))
            };
            let second = format!("These {when}: {what}");
            rows += &row(&icon("file", ""), &draft.name, &second, "");
        }
        Ok(group(
            "Writing a job",
            &rows,
            "No password or key, no other job and no accounts are sent. The job that is added does not use the \
             assistant.",
        ))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_site_keeps_the_name_of_whoever_allowed_it_until_it_is_taken_back() {
        let line = |by: &str, sites: &[&str]| {
            format!(r#"{{"by":"{by}","did":"sites","job":"rates","run":null,"sites":{sites:?},"when":1}}"#) + "\n"
        };
        let decisions = line("sam", &["a.example"])
            + &line("ben", &["a.example", "b.example"])
            + &line("ben", &["b.example"])
            + &line("ada", &["b.example", "a.example"])
            + &line("sam", &["other.example"]).replace("rates", "hours");
        let by = super::allowed_by(&decisions, "rates");
        let by: Vec<_> = by.iter().map(|(site, by)| (site.as_str(), by.as_str())).collect();
        assert_eq!(by, [("a.example", "ada"), ("b.example", "ben")]);
    }

    #[test]
    fn the_list_names_the_two_sites_and_nothing_else() {
        let sites: Vec<_> = super::own_sites().into_iter().map(|(site, _)| site).collect();
        assert_eq!(sites, ["pool.ntp.org", "raw.githubusercontent.com"]);
    }
}
