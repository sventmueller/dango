//! The sections of a server's window: a row per account with a menu of what can be done.

use ide_accounts::wire::{AgentAccounts, ListedAccount};
use ide_ui_common::build;
use ide_ui_common::util::{item, ns, separator, set_label, set_target, symbol};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadOnly, sel};
use objc2_app_kit::{NSPopUpButton, NSView};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::KeptWindow;
use crate::form::{self, Row};
use crate::model::kept::account_detail;
use crate::server_network::day_and_time;

impl KeptWindow {
    pub(super) fn sections(&self) -> Vec<Retained<NSView>> {
        let mtm = self.mtm();
        let mut views = Vec::new();
        if let Some(why) = &*self.ivars().problem.borrow() {
            let problem = form::problem(mtm);
            problem.setStringValue(&ns(why));
            problem.setHidden(false);
            views.push(problem.into_super().into_super());
        }
        self.add_accounts(&mut views);
        if views.is_empty() {
            views.push(form::note(mtm, t("Lädt …")));
        }
        views
    }

    fn add_accounts(&self, views: &mut Vec<Retained<NSView>>) {
        let mtm = self.mtm();
        let listed = self.ivars().accounts.borrow();
        let Some(listed) = &*listed else { return };
        views.push(form::note(
            mtm,
            t(
                "Sitzungen, Aufträge und Automationen auf diesem Server arbeiten mit den Anmeldungen, die dort liegen. Angemeldet wird in einem Terminal auf dem Server.",
            ),
        ));
        let automatic = form::switch(mtm, self, sel!(ideKeptAutomatic:), listed.automatic);
        let about = t(
            "Erreicht ein Abo sein Limit, arbeiten laufende und neue Sitzungen mit dem nächsten freien Abo desselben Agenten weiter.",
        );
        views.push(form::grid(
            mtm,
            &[Row::new(mtm, t("Abo am Limit automatisch wechseln"), &automatic).detail(mtm, about)],
        ));
        for (index, group) in listed.agents.iter().enumerate() {
            views.push(form::heading(mtm, &group.name));
            let rows: Vec<Row> = (group.accounts.iter())
                .map(|account| self.account_row(group, account))
                .collect();
            views.push(form::grid(mtm, &rows));
            let add = build::button(mtm, t("Weiteres Abo anmelden …"), self, sel!(ideKeptSignIn:));
            add.setTag(isize::try_from(index).unwrap_or(-1));
            set_label(&add, Some(&format!("{}: {}", t("Weiteres Abo anmelden …"), group.name)));
            views.push(add.into_super().into_super());
        }
    }

    fn account_row(&self, group: &AgentAccounts, account: &ListedAccount) -> Row {
        let mtm = self.mtm();
        let active = account.id == group.active;
        let menu = self.more(
            &account.name,
            &format!("{}\n{}", group.agent, account.id),
            &[
                (t("Für neue Sitzungen verwenden"), sel!(ideKeptUse:), !active),
                (t("Umbenennen …"), sel!(ideKeptRename:), true),
            ],
            (!account.own).then_some((t("Entfernen …"), sel!(ideKeptForget:))),
        );
        let row = Row::new(mtm, &account.name, &menu);
        match account_detail(account, active, &day_and_time) {
            Some(detail) => row.detail(mtm, &detail),
            None => row,
        }
    }

    /// The pull-down of `subject`, whose row is titled `name`: `items` as title, action and whether it can be chosen
    /// now, and `last`, which takes it away.
    fn more(
        &self,
        name: &str,
        subject: &str,
        items: &[(&str, Sel, bool)],
        last: Option<(&str, Sel)>,
    ) -> Retained<NSPopUpButton> {
        let mtm = self.mtm();
        let more = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(44.0, 24.0)),
            true,
        );
        more.setAutoenablesItems(false);
        let words = tf("Aktionen für {}", &[name]);
        more.setToolTip(Some(&ns(&words)));
        set_label(&more, Some(&words));
        let Some(menu) = more.menu() else { return more };
        let picture = item(mtm, "", None, "");
        picture.setImage(symbol("ellipsis.circle", &words).as_deref());
        menu.addItem(&picture);
        let add = |title: &str, action: Sel, can: bool| {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, self);
            // SAFETY: Any object may be represented; the action reads it back as the string it is.
            unsafe { entry.setRepresentedObject(Some(&ns(subject))) };
            entry.setEnabled(can);
            menu.addItem(&entry);
        };
        for (title, action, can) in items {
            add(title, *action, *can);
        }
        if let Some((title, action)) = last {
            menu.addItem(&separator(mtm));
            add(title, action, true);
        }
        more
    }
}
