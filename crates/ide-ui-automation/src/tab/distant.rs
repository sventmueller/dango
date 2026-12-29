//! Which project of another server an automation's order goes to (E645), as that server allows it now.

use std::cell::{OnceCell, RefCell};

use ide_automations::Distant;
use ide_automations::wire::{Call, Target, Targets};
use ide_ui_common::util::{ns, set_label};
use ide_ui_settings::form::{self as page, Row};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{NSPopUpButton, NSTextField};
use splat_i18n::{t, tf};

use super::AutomationTab;
use super::form::picked;
use crate::draft::{Draft, Kind};
use crate::host::Answer;

pub(super) struct TargetForm {
    pub(super) menu: Retained<NSPopUpButton>,
    /// What the menu offers, its first entry being none until the user picked one.
    offered: RefCell<Vec<Option<Distant>>>,
    note: OnceCell<Retained<NSTextField>>,
}

fn distant(target: &Target) -> Distant {
    Distant {
        server: target.server.clone(),
        project: target.project.clone(),
        server_name: target.server_name.clone(),
        project_name: target.project_name.clone(),
        text: String::new(),
    }
}

fn is_same(one: &Distant, other: &Distant) -> bool {
    one.server == other.server && one.project == other.project
}

/// `kept`, or none where nothing is picked, and what the servers offer beside it.
fn offered(kept: Option<&Distant>, targets: &[Target]) -> Vec<Option<Distant>> {
    let others = targets.iter().map(distant);
    let others = others.filter(|other| !kept.is_some_and(|kept| is_same(kept, other)));
    std::iter::once(kept.cloned()).chain(others.map(Some)).collect()
}

fn title(offered: Option<&Distant>) -> String {
    offered.map_or_else(
        || t("Projekt wählen").to_owned(),
        |distant| format!("{} · {}", distant.project_name, distant.server_name),
    )
}

/// What the row says of the picked project; `targets` is none until the server answered.
fn words(kept: Option<&Distant>, targets: Option<&Targets>) -> String {
    let Some(targets) = targets else {
        return t("Lädt …").to_owned();
    };
    let found = kept.map(|kept| (kept, targets.targets.iter().find(|one| is_same(kept, &distant(one)))));
    match found {
        Some((_, Some(target))) if target.unasked => tf(
            "Beginnt auf {} ohne Rückfrage, höchstens fünfmal am Tag.",
            &[&target.server_name],
        ),
        Some((_, Some(target))) => tf("{} fragt dich vor jedem Auftrag.", &[&target.server_name]),
        Some((kept, None)) if targets.away.contains(&kept.server_name) => {
            tf("{} ist gerade nicht erreichbar.", &[&kept.server_name])
        }
        Some((kept, None)) => tf("{} nimmt dort keine Aufträge mehr an.", &[&kept.server_name]),
        None if targets.targets.is_empty() && !targets.away.is_empty() => {
            tf("Gerade nicht erreichbar: {}", &[&targets.away.join(", ")])
        }
        None if targets.targets.is_empty() => {
            t("Kein anderer Server nimmt Aufträge von diesem an. Das erlaubst du in den Einstellungen unter Server.")
                .to_owned()
        }
        None => t("Der andere Server führt den Auftrag aus und fragt dich dort.").to_owned(),
    }
}

impl TargetForm {
    pub(super) fn new(tab: &AutomationTab, draft: &Draft) -> TargetForm {
        let choice = (tab as &AnyObject, sel!(ideAutomationChoice:));
        let offered = offered(draft.target.as_ref(), &[]);
        let titles = offered.iter().map(|one| title(one.as_ref()));
        TargetForm {
            menu: page::popup(tab.mtm(), choice, titles, 0),
            offered: RefCell::new(offered),
            note: OnceCell::new(),
        }
    }

    pub(super) fn row(&self, mtm: MainThreadMarker) -> Row {
        let row = Row::new(mtm, t("Projekt"), &self.menu).detail(mtm, &words(None, None));
        if let Some(note) = row.detail_field() {
            drop(self.note.set(note.retain()));
        }
        set_label(&self.menu, Some(t("Projekt")));
        row
    }

    pub(super) fn take_in(&self, draft: &mut Draft) {
        if let Some(picked) = picked(&self.menu, &self.offered.borrow()) {
            draft.target.clone_from(picked);
        }
    }

    /// Offers `targets` beside what `draft` has, which stays picked.
    fn show(&self, draft: &Draft, targets: Option<&Targets>) {
        let kept = draft.target.as_ref();
        if let Some(targets) = targets {
            let next = offered(kept, &targets.targets);
            // The order of the entries stays as it was when one of them is picked.
            let is_known = next.iter().all(|one| self.offered.borrow().contains(one));
            if !is_known {
                self.menu.removeAllItems();
                for one in &next {
                    self.menu.addItemWithTitle(&ns(&title(one.as_ref())));
                }
                self.menu.selectItemAtIndex(0);
                *self.offered.borrow_mut() = next;
            }
        }
        if let Some(note) = self.note.get() {
            note.setStringValue(&ns(&words(kept, targets)));
        }
    }
}

impl AutomationTab {
    /// Asks where orders can go, once an order for another server is edited.
    pub(super) fn read_targets(&self) {
        let ivars = self.ivars();
        let is_distant = |draft: &Draft| draft.kind == Kind::Distant;
        if !ivars.draft.borrow().as_ref().is_some_and(is_distant) {
            return;
        }
        self.show_targets();
        if ivars.targets_asked.replace(true) {
            return;
        }
        self.ask(Call::Targets {}, |me, answer| {
            match answer {
                Ok(Answer::Targets(targets)) => *me.ivars().targets.borrow_mut() = Some(targets),
                Ok(_) => {}
                Err(why) => me.say_problem(Some(&why.0)),
            }
            me.show_targets();
        });
    }

    fn show_targets(&self) {
        let ivars = self.ivars();
        if let (Some(form), Some(draft)) = (ivars.form.borrow().as_ref(), ivars.draft.borrow().as_ref()) {
            form.target.show(draft, ivars.targets.borrow().as_ref());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(server: &str, unasked: bool) -> Target {
        Target {
            server: server.into(),
            server_name: server.to_uppercase(),
            project: "w".into(),
            project_name: "site".into(),
            unasked,
        }
    }

    #[test]
    fn what_was_picked_stays_first_and_stands_there_once() {
        let targets = [target("a", false), target("b", true)];
        let kept = distant(&targets[1]);
        let list = offered(Some(&kept), &targets);
        assert_eq!(list, [Some(kept), Some(distant(&targets[0]))]);
        assert_eq!(offered(None, &targets).len(), 3);
        assert_eq!(title(Some(&distant(&targets[0]))), "site · A");
    }

    #[test]
    fn the_row_says_whether_the_order_begins_without_a_question() {
        let targets = Targets {
            targets: vec![target("a", false), target("b", true)],
            away: vec!["C".into()],
        };
        let of = |server| words(Some(&distant(&target(server, false))), Some(&targets));
        assert!(of("a").contains("fragt dich"));
        assert!(of("b").contains("ohne Rückfrage"));
        assert!(of("c").contains("nicht erreichbar"));
        assert!(of("d").contains("keine Aufträge mehr"));
        assert!(words(None, Some(&Targets::default())).contains("Einstellungen"));
    }
}
