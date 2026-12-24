//! What a job asked for on the network and was refused, as a question that
//! is answered with yes or no (#386). The dashboard's button and the command
//! `pipeos allow` both answer through [`allow`], so that they leave the same
//! behind. Nobody types a site's name: it is the one the job asked for.

use door::{Job, OLDER_REFUSED, Request, Response, in_the_office};

/// One thing a job waits to be allowed.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Wanted {
    pub job: String,
    pub site: String,
    /// The site is allowed, and protects what is sent only in the older way.
    pub older: bool,
}

impl Wanted {
    /// The question, in a sentence without its question mark.
    pub fn sentence(&self) -> String {
        if self.older {
            format!(
                "{} wants to reach {}, which protects what is sent in an older way",
                self.job, self.site
            )
        } else if in_the_office(&self.site) {
            format!("{} wants to reach {}, in this office", self.job, self.site)
        } else {
            format!("{} wants to reach {}", self.job, self.site)
        }
    }
}

fn lists(job: &Job, site: &str) -> bool {
    job.egress.hosts.iter().any(|allowed| {
        allowed == site
            || allowed
                .strip_prefix('*')
                .and_then(|end| site.strip_suffix(end))
                .is_some_and(|first| !first.is_empty() && !first.contains('.'))
    })
}

/// What a job's last run was refused and could be allowed now. A refusal
/// with another reason (a port, a name nobody knows) is not a question.
pub fn of(job: &Job) -> Vec<Wanted> {
    let Some(last) = job.runs.first() else {
        return Vec::new();
    };
    let wanted = |refused: &String| {
        let (site, older) = match refused.strip_suffix(OLDER_REFUSED) {
            Some(site) => (site, true),
            None => (refused.as_str(), false),
        };
        let asked = if older {
            !job.egress.allow_tls12
        } else {
            !site.contains([' ', ':']) && !lists(job, site)
        };
        asked.then(|| Wanted {
            job: job.name.clone(),
            site: site.into(),
            older,
        })
    };
    last.network.blocked.iter().filter_map(wanted).collect()
}

/// Lets the job reach the site from its next run, with whatever that takes.
pub fn allow(
    ask: &dyn Fn(&Request) -> Result<Response, String>,
    job: &Job,
    site: &str,
    by: &str,
) -> Result<(), String> {
    let site = site.trim().to_ascii_lowercase();
    let (name, by) = (job.name.clone(), by.to_string());
    if !lists(job, &site) {
        if in_the_office(&site) && !job.egress.allow_lan {
            ask(&Request::SetJobLan {
                job: name.clone(),
                allow_lan: true,
                by: by.clone(),
            })?;
        }
        let mut hosts = job.egress.hosts.clone();
        hosts.push(site.clone());
        ask(&Request::SetEgress {
            job: name.clone(),
            hosts,
            max_bytes: job.egress.max_bytes,
            by: by.clone(),
        })?;
    }
    let older = of(job).iter().any(|one| one.older && one.site == site);
    if older {
        ask(&Request::SetJobTls12 {
            job: name,
            allow_tls12: true,
            by,
        })?;
    }
    Ok(())
}

/// Takes a site back. With the last one in the office gone, the office is
/// closed to the job again.
pub fn forget(
    ask: &dyn Fn(&Request) -> Result<Response, String>,
    job: &Job,
    site: &str,
    by: &str,
) -> Result<(), String> {
    let hosts: Vec<String> = job.egress.hosts.iter().filter(|one| *one != site).cloned().collect();
    let office_left = hosts.iter().any(|one| in_the_office(one));
    ask(&Request::SetEgress {
        job: job.name.clone(),
        hosts,
        max_bytes: job.egress.max_bytes,
        by: by.into(),
    })?;
    if job.egress.allow_lan && !office_left {
        ask(&Request::SetJobLan {
            job: job.name.clone(),
            allow_lan: false,
            by: by.into(),
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use door::{EgressPolicy, EgressSummary, JobRun};

    use super::*;

    fn job(hosts: &[&str], refused: &[&str]) -> Job {
        Job {
            name: "rates".into(),
            when: None,
            next: None,
            trusted: false,
            to_files: false,
            running: false,
            kept: false,
            keys: Vec::new(),
            waits: Vec::new(),
            current: None,
            runs: vec![JobRun {
                at: String::new(),
                seconds: 1,
                problem: None,
                network: EgressSummary {
                    allowed: Vec::new(),
                    blocked: refused.iter().map(ToString::to_string).collect(),
                },
            }],
            egress: EgressPolicy {
                hosts: hosts.iter().map(ToString::to_string).collect(),
                ..EgressPolicy::default()
            },
        }
    }

    #[test]
    fn only_what_a_yes_would_change_is_asked() {
        let refused = [
            "ecb.europa.eu",
            "api.example.com",
            "a.files.example.com",
            "old.example.org (TLS 1.2 refused)",
            "odd.example.org:8080 (port refused)",
            "gone.example.org (no such name)",
        ];
        let asked = of(&job(&["api.example.com", "*.files.example.com"], &refused));
        let sites: Vec<_> = asked.iter().map(|one| (one.site.as_str(), one.older)).collect();
        assert_eq!(sites, [("ecb.europa.eu", false), ("old.example.org", true)]);
    }
}
