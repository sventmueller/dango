//! The CI tab of the settings: the host rules that say which service runs on a host whose name does not tell, and
//! the OAuth apps the browser login uses on hosts other than github.com and gitlab.com. Only the user sets either.

use std::cell::{OnceCell, RefCell};

use ide_ci::Kind;
use ide_core::settings::Settings;
use ide_ui_common::alert::{Alert, Role, first};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControlTextEditingDelegate, NSLayoutAttribute, NSPopUpButton, NSStackView, NSTableColumn, NSTableView,
    NSTableViewDataSource, NSTableViewDelegate, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSNotification, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::{form, list_bar};
use crate::model::ci::{app_rows, host_rows, service_name, with_rule};
use ide_ui_common::util::{guarded, ns};

const TABLE_HEIGHT: f64 = 110.0;

/// The two lists of the tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub enum List {
    /// The host rules.
    Hosts,
    /// The OAuth apps.
    Apps,
}

#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub struct CiIvars {
    hosts: RefCell<Vec<String>>,
    apps: RefCell<Vec<String>>,
    views: OnceCell<Views>,
}

struct Views {
    hosts: Retained<NSTableView>,
    apps: Retained<NSTableView>,
    remove_host: Retained<NSButton>,
    remove_app: Retained<NSButton>,
    problem: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `CiSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECiSettings"]
    #[ivars = CiIvars]
    pub struct CiSettings;

    unsafe impl NSObjectProtocol for CiSettings {}

    unsafe impl NSControlTextEditingDelegate for CiSettings {}

    unsafe impl NSTableViewDataSource for CiSettings {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn row_count(&self, table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.rows(self.list_of(table)).len()).unwrap_or(0))
        }
    }

    unsafe impl NSTableViewDelegate for CiSettings {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, table: &NSTableView, column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || {
                let index: usize = column?.identifier().to_string().parse().ok()?;
                let row = self.rows(self.list_of(table)).into_iter().nth(usize::try_from(row).ok()?)?;
                Some(form::cell(self.mtm(), row.get(index)?))
            })
        }

        #[unsafe(method(tableViewSelectionDidChange:))]
        fn selection_changed(&self, _notification: &NSNotification) {
            guarded((), || self.update_buttons());
        }
    }

    impl CiSettings {
        #[unsafe(method(ideAddCiHost:))]
        fn add_host_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_host());
        }

        #[unsafe(method(ideRemoveCiHost:))]
        fn remove_host_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remove_selected(List::Hosts));
        }

        #[unsafe(method(ideRemoveCiApp:))]
        fn remove_app_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remove_selected(List::Apps));
        }
    }
);

impl CiSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<CiSettings> {
        let this = Self::alloc(mtm).set_ivars(CiIvars {
            hosts: RefCell::new(Vec::new()),
            apps: RefCell::new(Vec::new()),
            views: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<CiSettings> = unsafe { msg_send![super(this), init] };
        this.read();
        this
    }

    /// Reads both lists from the user's settings again and shows them.
    pub(crate) fn reload(&self) {
        self.read();
        if let Some(views) = self.ivars().views.get() {
            views.hosts.reloadData();
            views.apps.reloadData();
        }
        self.update_buttons();
    }

    fn read(&self) {
        let settings = Settings::load_user();
        let host = crate::host::host();
        *self.ivars().hosts.borrow_mut() = settings.get(host.ci_hosts());
        *self.ivars().apps.borrow_mut() = settings.get(host.ci_oauth_clients());
    }

    fn list_of(&self, table: &NSTableView) -> List {
        match self.ivars().views.get() {
            Some(views) if std::ptr::eq(table, &*views.apps) => List::Apps,
            _ => List::Hosts,
        }
    }

    /// The rows of `list` as the table shows them: the place, then the service or the app id.
    pub(crate) fn rows(&self, list: List) -> Vec<[String; 2]> {
        match list {
            List::Hosts => host_rows(&self.ivars().hosts.borrow()),
            List::Apps => app_rows(&self.ivars().apps.borrow()),
        }
    }

    fn update_buttons(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        views.remove_host.setEnabled(views.hosts.selectedRow() >= 0);
        views.remove_app.setEnabled(views.apps.selectedRow() >= 0);
    }

    fn set_problem(&self, problem: Option<&str>) {
        let Some(views) = self.ivars().views.get() else { return };
        views.problem.setStringValue(&ns(problem.unwrap_or("")));
        form::show(&views.problem, problem.is_some());
    }

    /// Writes `entries` as the setting of `list` and tells the CI panels.
    fn store(&self, list: List, entries: &[String]) {
        let mut settings = Settings::load_user();
        let host = crate::host::host();
        let written = match list {
            List::Hosts => settings.set(host.ci_hosts(), &entries.to_vec()),
            List::Apps => settings.set(host.ci_oauth_clients(), &entries.to_vec()),
        };
        if let Err(error) = written {
            ide_ui_common::diag::report("saving the CI settings", error);
        }
        self.reload();
        host.ci_changed();
    }

    fn remove_selected(&self, list: List) {
        let Some(views) = self.ivars().views.get() else { return };
        let table = match list {
            List::Hosts => &views.hosts,
            List::Apps => &views.apps,
        };
        let Ok(row) = usize::try_from(table.selectedRow()) else {
            return;
        };
        let mut entries = match list {
            List::Hosts => self.ivars().hosts.borrow().clone(),
            List::Apps => self.ivars().apps.borrow().clone(),
        };
        if row < entries.len() {
            entries.remove(row);
            self.store(list, &entries);
        }
    }

    /// Keeps the rule `place` is run by `kind`, in place of one for the same place; else says why not.
    fn add_rule(&self, place: &str, kind: Kind) {
        let entries = with_rule(&self.ivars().hosts.borrow(), place, kind);
        match entries {
            Ok(entries) => {
                self.set_problem(None);
                self.store(List::Hosts, &entries);
            }
            Err(problem) => self.set_problem(Some(&problem.0)),
        }
    }

    /// The sheet that asks for a host and its service.
    fn ask_host(&self) {
        let Some(window) = self.ivars().views.get().and_then(|v| v.hosts.window()) else {
            return;
        };
        let mtm = self.mtm();
        let field = NSTextField::textFieldWithString(&ns(""), mtm);
        field.setPlaceholderString(Some(&ns("git.example.com")));
        let service = NSPopUpButton::new(mtm);
        for kind in [Kind::GitHub, Kind::GitLab] {
            service.addItemWithTitle(&ns(service_name(kind)));
        }
        service.selectItemAtIndex(1);
        let accessory = NSStackView::new(mtm);
        accessory.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        accessory.setAlignment(NSLayoutAttribute::Leading);
        accessory.setSpacing(ide_ui_common::style::space::M);
        accessory.addArrangedSubview(&field);
        accessory.addArrangedSubview(&service);
        field.widthAnchor().constraintEqualToConstant(300.0).setActive(true);
        accessory.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 56.0)));
        let this = self.retain();
        Alert::new(mtm, t("CI-Host hinzufügen"))
            .informative(t(
                "Der Host, mit Port und Pfad, wo der Dienst sie braucht, etwa „code.example.com:8443/gitlab“.",
            ))
            .button(t("Hinzufügen"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .accessory(&accessory)
            .focus(&field)
            .sheet(&window, move |response| {
                if !first(response) {
                    return;
                }
                let kind = if service.indexOfSelectedItem() == 0 {
                    Kind::GitHub
                } else {
                    Kind::GitLab
                };
                this.add_rule(&field.stringValue().to_string(), kind);
            });
    }

    /// The tab's view.
    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let (hosts, hosts_scroll) = form::table(mtm, self, &[(t("Host"), 320.0), (t("Dienst"), 0.0)], TABLE_HEIGHT);
        let (apps, apps_scroll) = form::table(mtm, self, &[(t("Host"), 320.0), (t("App-ID"), 0.0)], TABLE_HEIGHT);
        let add_host = list_bar::button(mtm, true, t("CI-Host hinzufügen"), self, sel!(ideAddCiHost:));
        let remove_host = list_bar::button(mtm, false, t("CI-Host entfernen"), self, sel!(ideRemoveCiHost:));
        let remove_app = list_bar::button(mtm, false, t("OAuth-App entfernen"), self, sel!(ideRemoveCiApp:));
        let problem = form::problem(mtm);
        let views: [Retained<NSView>; 9] = [
            form::heading(mtm, t("Hosts mit CI-Dienst")),
            form::note(
                mtm,
                t(
                    "Für Hosts, deren Name nicht verrät, welcher Dienst dort läuft. Nur du legst sie fest: ein Projekt könnte sonst einen Token an einen fremden Host schicken.",
                ),
            ),
            hosts_scroll,
            list_bar::bar(mtm, &[&add_host, &remove_host], &[]),
            problem.clone().into_super().into_super(),
            form::heading(mtm, t("OAuth-Apps für die Browser-Anmeldung")),
            form::note(
                mtm,
                t(
                    "Auf anderen Hosts als github.com und gitlab.com fragt die Browser-Anmeldung einmal nach der ID der dort registrierten App. Entfernst du sie, fragt sie beim nächsten Mal neu.",
                ),
            ),
            apps_scroll,
            list_bar::bar(mtm, &[&remove_app], &[]),
        ];
        let stack = form::stack(mtm, &views);
        let _ = self.ivars().views.set(Views {
            hosts,
            apps,
            remove_host,
            remove_app,
            problem,
        });
        self.update_buttons();
        form::page(mtm, &stack)
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
