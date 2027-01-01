//! Shutting boxes down and restarting them from a page, for an Owner: this
//! box, another box of the cluster, or every box
//! (`docs/boot-and-update.md` section 16).

use door::{Account, Power};

use super::Web;
use super::html::{
    Look, buttons, choosing_button, first_in_form, form_of, group, icon, link_button, option, row, select,
};
use super::http::{Answer, Asked};

/// What the form sends for "Every box".
const EVERY: &str = "every";

impl Web {
    /// The form: on the Cluster page, and on the first page of a box that is
    /// by itself.
    pub(super) fn power_form(&self) -> String {
        let members = self.boxes.members();
        // a member that is a program on a computer is stopped on that
        // computer, and a box that is off is started by its button
        let boxes: Vec<_> = members
            .iter()
            .filter(|one| !one.no_work && (one.is_this || one.up))
            .collect();
        if boxes.is_empty() && !members.is_empty() {
            return String::new();
        }
        let mut options: String = boxes
            .iter()
            .map(|one| {
                let name = if one.is_this {
                    format!("{} (this box)", one.name)
                } else {
                    one.name.clone()
                };
                option(Some(&one.id), &name)
            })
            .collect();
        if boxes.len() > 1 {
            options += &option(Some(EVERY), "Every box");
        }
        let which = if boxes.len() > 1 || boxes.iter().any(|one| !one.is_this) {
            select("Box", "id", &options)
        } else {
            String::new()
        };
        let pressed: String = Power::EVERY
            .into_iter()
            .map(|how| choosing_button(Look::Soft, "how", how.name(), how.called()))
            .collect();
        let inside = group(
            "Shut down or restart",
            &which,
            "The firmware's settings are the machine's own, such as what it starts from. They show on its own screen.",
        ) + &buttons(&pressed);
        first_in_form(
            &form_of("/cluster/power", "", &inside),
            r#"data-sure="Do this now?" data-lost="Work that is running there stops. A box that is shut down stays off until somebody presses its power button. A machine with no disk comes back as a new one, and is accepted again.""#,
        )
    }

    /// An Owner pressed one of the three. The other boxes are asked first,
    /// and this one last: once it is going it asks nobody.
    pub(super) fn power(&self, who: &Account, asked: &Asked) -> Answer {
        let Some(how) = Power::named(asked.typed("how")) else {
            return self.cluster(who, "choose what the box is to do");
        };
        let id = asked.typed("id");
        let members = self.boxes.members();
        let every = id == EVERY;
        let mut said = String::new();
        let mut say = |name: &str, done: Result<bool, String>| {
            let ((mark, colour), words) = match done {
                Ok(true) => (("yes", "ok"), how.doing().to_string()),
                Ok(false) => (("no", "bad"), "does not answer, and was left as it is".to_string()),
                Err(why) => (("no", "bad"), format!("was left as it is: {why}")),
            };
            said += &row(&icon(mark, colour), name, &words, "");
        };
        for one in members.iter().filter(|one| !one.is_this && !one.no_work) {
            if (every && one.up) || one.id == id {
                say(&one.name, self.boxes.ask_for_power(&one.id, how));
            }
        }
        let this = members.iter().find(|one| one.is_this);
        let here = match this {
            Some(this) => this.id == id || (every && !this.no_work),
            None => true,
        };
        if here || id.is_empty() {
            let name = this.map_or("This box", |this| this.name.as_str());
            say(name, self.boxes.power(how).map(|()| true));
        }
        let hint = match how {
            Power::Off => "A box that is shut down stays off until somebody presses its power button.",
            Power::Restart => "A box is back in about a minute.",
            Power::Firmware => {
                "Each box shows its firmware's settings on its own screen, and starts when they are left."
            }
        };
        let back = if self.boxes.in_a_cluster() { "/cluster" } else { "/" };
        let body = group("Asked", &said, hint) + &buttons(&link_button(Look::Soft, back, "Back"));
        Answer::page(200, self.page(who, back, "Shut down or restart", &body))
    }
}
