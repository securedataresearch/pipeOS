//! A pass, for an Owner (#746, `docs/boot-and-update.md` section 15): while
//! it holds, a machine with no disk that starts from this box joins with no
//! yes for that machine, as one that only works, and leaves at the pass's
//! end. It is under the switch that lets machines start from this box, and
//! only while that is on.

use door::{Account, Request, Response};

use super::Web;
use super::html::{Look, button, field, group, hidden, icon, press, row, small_form};
use super::http::{Answer, Asked};
use super::pages::moment;

impl Web {
    /// The pass that holds, with the button that ends it; or the form that
    /// makes one. Nothing on a box that machines do not start from.
    pub(super) fn pass_form(&self) -> String {
        if !matches!(self.ask(&Request::Netboot {}), Ok(Response::Netboot { on: true })) {
            return String::new();
        }
        let Ok(Response::Pass { pass }) = self.ask(&Request::Pass {}) else {
            return String::new();
        };
        let hint = "With a pass, machines that start from this box join without being accepted one by one. Such a \
                    machine is given work and nothing else: no account, no key, and it accepts nobody. When the \
                    pass ends, the machines it let in leave and switch off. Whatever machine starts from this box \
                    while the pass holds comes in by it.";
        match pass {
            Some(pass) => {
                let sure = r#" data-sure="End this pass?" data-lost="No more machines come in by it. The machines it let in stay until its time.""#;
                let end = press(
                    "/cluster/pass",
                    sure,
                    &hidden("end", "yes"),
                    &button(Look::Soft, "End this pass"),
                );
                let machines = if pass.machines == 1 { "machine" } else { "machines" };
                let title = format!("A pass for {} {machines}, until {}", pass.machines, moment(pass.until));
                let used = format!("{} came in by it", pass.used);
                group("A pass", &row(&icon("yes", "ok"), &title, &used, &end), hint)
            }
            None => {
                let fields = field("How many machines", "machines", "number", "20", r#"min="1" max="100""#)
                    + &field("For how many hours", "hours", "number", "1", r#"min="1" max="72""#);
                small_form("/cluster/pass", &group("A pass", &fields, hint), "Make a pass")
            }
        }
    }

    /// An Owner made a pass, or ended it.
    pub(super) fn set_pass(&self, who: &Account, asked: &Asked) -> Answer {
        let done = if asked.typed("end") == "yes" {
            self.ask(&Request::EndPass {})
        } else {
            let number = |name: &str| asked.typed(name).trim().parse::<u32>().ok();
            match (number("machines"), number("hours")) {
                (Some(machines), Some(hours)) => self.ask(&Request::MakePass { machines, hours }),
                _ => Err("say how many machines, and for how many hours".into()),
            }
        };
        match done {
            Ok(_) if self.boxes.in_a_cluster() => Answer::go_to("/cluster"),
            Ok(_) => Answer::go_to("/"),
            Err(why) => self.cluster(who, &why),
        }
    }
}
