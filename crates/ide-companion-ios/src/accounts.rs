//! The screen from the settings that switches the agent accounts of the user's Macs (E238) and shows how much of their
//! plans each login used; adding, renaming and removing accounts stays on the Mac.

use std::cell::RefCell;
use std::rc::Rc;

use ide_companion::{AccountShown, Accounts, Action, Snapshots};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSNumber, NSNumberFormatter, NSNumberFormatterStyle};
use objc2_ui_kit::{UIListContentConfiguration, UIViewController};
use splat_i18n::t;

use crate::accounts_model::Model;
use crate::appearance::ns;
use crate::list::{ListController, Row, Screen, Section};

/// The screen, listing the accounts `offered` by each Mac with that Mac's name; the `demo` sends nothing.
pub(crate) fn controller(
    mtm: MainThreadMarker,
    offered: &[(String, Accounts)],
    demo: bool,
) -> Retained<UIViewController> {
    let screen = AccountsScreen(Rc::new(Shared {
        model: RefCell::new(Model::new(offered)),
        demo,
    }));
    Retained::into_super(Retained::into_super(ListController::new(
        mtm,
        t("Agentenkonten"),
        screen,
    )))
}

/// What the screen and its rows' taps share.
struct Shared {
    model: RefCell<Model>,
    demo: bool,
}

struct AccountsScreen(Rc<Shared>);

impl Screen for AccountsScreen {
    /// Shows the accounts as the Macs listed them last and has each Mac read the usage whose report is old, which its
    /// next snapshot brings.
    fn load(&self, list: &ListController) {
        if !self.0.demo {
            for target in self.0.model.borrow().targets() {
                read_usage(list.mtm(), target);
            }
        }
        show(list, &self.0);
    }

    fn snapshots_changed(&self, list: &ListController, snapshots: &Snapshots) {
        if self.0.demo {
            return;
        }
        self.0.model.borrow_mut().update(&snapshots.accounts());
        show(list, &self.0);
    }
}

fn show(list: &ListController, shared: &Rc<Shared>) {
    let model = shared.model.borrow();
    if model.sections().is_empty() {
        return list.nothing(
            "person.crop.circle",
            t("Keine Konten"),
            Some(t(
                "Konten sind nur zu sehen, solange Dango auf dem Mac läuft. Schalte in Dango auf dem Mac unter Einstellungen > Agenten „Mehrere Konten verwenden“ ein.",
            )),
        );
    }
    let last = model.sections().len() - 1;
    let footer = t(
        "Ein Wechsel gilt für neue Sitzungen; laufende behalten ihr Konto. Konten hinzufügen und entfernen geht in Dango auf dem Mac.",
    );
    let sections = (model.sections().iter().enumerate())
        .map(|(at, section)| Section {
            header: model.header(at),
            footer: (at == last).then(|| footer.to_owned()),
            rows: (section.accounts.iter().enumerate())
                .map(|(row, account)| account_row(list.mtm(), shared, (at, row), account))
                .collect(),
        })
        .collect();
    drop(model);
    list.show(sections);
}

fn account_row(mtm: MainThreadMarker, shared: &Rc<Shared>, at: (usize, usize), account: &AccountShown) -> Row {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(&account.name)));
    content.setSecondaryText(Some(&ns(&usage_line(account))));
    let shared = Rc::clone(shared);
    Row {
        tap: Some(Rc::new(move |list: &ListController| choose(list, &shared, at))),
        checked: account.active,
        ..Row::plain(content)
    }
}

/// Makes the account the agent's active one at once and has its Mac switch, taking the mark back if the Mac refuses.
fn choose(list: &ListController, shared: &Rc<Shared>, (section, row): (usize, usize)) {
    let Some(action) = shared.model.borrow_mut().choose(section, row) else {
        return;
    };
    show(list, shared);
    let (back, sent) = (Rc::clone(shared), action.clone());
    crate::screen::perform(list, action, shared.demo, move |list: &ListController, ok| {
        if !ok {
            back.model.borrow_mut().failed(&sent);
            show(list, &back);
        }
    });
}

/// Asks the Mac that `target` names for the usage of its logins, without waiting for its answer.
fn read_usage(mtm: MainThreadMarker, target: String) {
    let sender = crate::context::sender(mtm);
    crate::context::with_cloud(mtm, move |cloud| {
        crate::link::send(cloud, sender, Action::ReadUsage { target }, Vec::new(), |sent| {
            if let Err(why) = sent {
                eprintln!("companion: usage not asked for: {why}");
            }
        });
    });
}

/// What the row says under an account: the plan's windows of a login, else that it bills by token.
fn usage_line(account: &AccountShown) -> String {
    if account.key {
        return t("API-Schlüssel, Abrechnung nach Tokens").to_owned();
    }
    if account.usage.is_empty() {
        return t("Verbrauch wird gelesen …").to_owned();
    }
    (account.usage.iter())
        .map(|usage| format!("{} {}", window_name(&usage.window), percent(usage.percent)))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// A plan's window as the Mac's account menu names it.
fn window_name(window: &str) -> String {
    match window {
        "five_hour" => t("5-Stundenlimit").to_owned(),
        "seven_day" => t("Wochenlimit").to_owned(),
        other => other.replace('_', " "),
    }
}

fn percent(percent: u8) -> String {
    let formatter = NSNumberFormatter::new();
    formatter.setNumberStyle(NSNumberFormatterStyle::PercentStyle);
    formatter.setMaximumFractionDigits(0);
    formatter
        .stringFromNumber(&NSNumber::new_f64(f64::from(percent) / 100.0))
        .map_or_else(|| format!("{percent} %"), |text| text.to_string())
}
