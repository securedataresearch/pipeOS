//! "What leaves this box" (#397): every site this box reaches beyond the
//! office's network, by itself and for its jobs, on one page.

use door::{Account, Role};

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

impl Web {
    pub(super) fn leaving(&self, who: &Account) -> Result<Answer, String> {
        let (jobs, _) = self.the_jobs()?;
        let own: String = own_sites()
            .into_iter()
            .map(|(site, what)| row(&icon("world", ""), site, what, ""))
            .collect();
        let reaching: Vec<_> = jobs.iter().filter(|job| !job.egress.hosts.is_empty()).collect();
        let of_jobs: String = reaching
            .iter()
            .map(|job| {
                let mut second = job.egress.hosts.join(", ");
                if job.egress.allow_lan {
                    second += ". It may also reach addresses in the office";
                }
                if job.egress.allow_tls12 {
                    second += ". An older kind of protection (TLS 1.2) is allowed";
                }
                let end = if who.role == Role::Owner {
                    format!(r#"<a class="btn" href="/jobs/one?job={}">Open</a>"#, esc(&job.name))
                } else {
                    String::new()
                };
                row(&icon("clock", ""), &job.name, &second, &end)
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
                "A job reaches only the sites an Owner allowed for it. What it sends anywhere else is dropped.",
            )
        };
        let mut today = row(
            &icon("key", ""),
            "The certificate of these pages",
            "Browsers accept no newer kind. One day somebody could pass as this box to a browser. What was sent before stays unreadable.",
            "",
        );
        today += &row(
            &icon("world", ""),
            if reaching.is_empty() {
                "GitHub"
            } else {
                "GitHub, and the sites that jobs reach"
            },
            "Their servers choose how a connection is protected. The list of versions is public, and is accepted only with both of its signatures.",
            "",
        );
        let body = group(
            "This box",
            &own,
            "Nothing else that this box starts sends anything beyond the office's network.",
        ) + &of_jobs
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
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_list_names_the_two_sites_and_nothing_else() {
        let sites: Vec<_> = super::own_sites().into_iter().map(|(site, _)| site).collect();
        assert_eq!(sites, ["pool.ntp.org", "raw.githubusercontent.com"]);
    }
}
