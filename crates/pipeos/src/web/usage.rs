//! The page Usage (#387): what the assistant has cost on this box, today,
//! this month and by job. It only shows.

use door::{Account, Request, Response, Used};

use super::html::{Look, group, icon, link_button, row, status};
use super::http::Answer;
use super::{NOT_AN_ANSWER, Web};
use crate::usage::{LEFT_OUT, PRICE, amount, cost, role};

fn figure(picture: &str, name: &str, second: &str, used: &Used) -> String {
    let end = status("", &cost(used));
    let second = format!("{second}{}", amount(used));
    row(&icon(picture, ""), name, &second, &end)
}

impl Web {
    pub(super) fn usage(&self, who: &Account) -> Result<Answer, String> {
        let Response::Usage {
            assistant,
            zone,
            today,
            month,
            jobs,
        } = self.ask(&Request::Usage {})?
        else {
            return Err(NOT_AN_ANSWER.into());
        };
        let mut body = String::new();
        if !assistant {
            let end = link_button(Look::Soft, "/secrets", "See secrets");
            let off = row(
                &icon("no", ""),
                "The assistant is off",
                "An Owner turns it on, on the Secrets page.",
                &end,
            );
            body += &group("", &off, "");
        }
        let of_box = figure("clock", "Today", "", &today) + &figure("clock", "This month", "", &month);
        body += &group("This box", &of_box, PRICE);
        let of_jobs: String = jobs
            .iter()
            .map(|one| match one.role.as_str() {
                // the job that writes scripts is the box's own: its name is nobody's
                "writer" => figure("person", role(&one.role), "", &one.month),
                _ => figure("person", &one.job, &format!("{}: ", role(&one.role)), &one.month),
            })
            .collect();
        let of_jobs = if of_jobs.is_empty() {
            row(
                &icon("person", ""),
                "No calls this month",
                "What each job used is shown here once it has called the assistant.",
                "",
            )
        } else {
            of_jobs
        };
        let hint = format!("{LEFT_OUT} Days are counted by {zone} time.");
        body += &group("This month by job", &of_jobs, &hint);
        Ok(Answer::page(200, self.page(who, "/usage", "Usage", &body)))
    }
}
