//! The CI tab of the settings: the host rules that say which service runs on a host whose name does not tell, and
//! the OAuth apps the browser login uses on hosts other than github.com and gitlab.com. Only the user sets either.

use std::cell::{OnceCell, RefCell};

use ide_ci::Kind;
use ide_core::settings::Settings;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::source::TableRows;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSControl, NSGridCellPlacement, NSGridRowAlignment, NSGridView, NSPopUpButton, NSTableView, NSTextField,
    NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect};
use splat_i18n::t;

use super::form;
use crate::model::ci::{app_rows, host_rows, with_rule};
use crate::model::without;
use ide_ui_common::list_bar;
use ide_ui_common::style::space;
use ide_ui_common::util::{guarded, label, ns, set_title_element};

const TABLE_HEIGHT: f64 = 110.0;
const FIELD_WIDTH: f64 = 240.0;
/// Names the field for the API's host in the sheet that adds a rule.
const API_FIELD: &str = "settings.ci.api";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub enum List {
    Hosts,
    Apps,
}

pub(crate) struct CiIvars {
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
    pub(crate) struct CiSettings;

    unsafe impl NSObjectProtocol for CiSettings {}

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

    pub(crate) fn reload(&self) {
        self.read();
        if let Some(views) = self.ivars().views.get() {
            views.hosts.reloadData();
            views.apps.reloadData();
        }
        self.update_buttons();
    }

    fn read(&self) {
        *self.ivars().hosts.borrow_mut() = Self::stored(List::Hosts);
        *self.ivars().apps.borrow_mut() = Self::stored(List::Apps);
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

    /// The entries of `list` as they are stored now, which may differ from those shown.
    fn stored(list: List) -> Vec<String> {
        let settings = Settings::load_user();
        let host = crate::host::host();
        match list {
            List::Hosts => settings.get(host.ci_hosts()),
            List::Apps => settings.get(host.ci_oauth_clients()),
        }
    }

    /// Writes `entries` as the setting of `list` and tells the CI panels.
    fn store(&self, list: List, entries: &[String]) {
        let mut settings = Settings::load_user();
        let host = crate::host::host();
        let written = match list {
            List::Hosts => settings.set(host.ci_hosts(), &entries.to_vec()),
            List::Apps => settings.set(host.ci_oauth_clients(), &entries.to_vec()),
        };
        ide_ui_common::unsaved::kept("saving the CI settings", written);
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
        let shown = match list {
            List::Hosts => &self.ivars().hosts,
            List::Apps => &self.ivars().apps,
        };
        let entry = shown.borrow().get(row).cloned();
        if let Some(entry) = entry {
            self.store(list, &without(Self::stored(list), &entry));
        }
    }

    /// Keeps the rule `place` is run by `kind`, with its API at `api` unless that is empty, in place of one for the same
    /// place; else says why not.
    fn add_rule(&self, place: &str, kind: Kind, api: &str) {
        let entries = with_rule(&Self::stored(List::Hosts), place, kind, api);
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
        let text_field = |placeholder: &str| {
            let field = NSTextField::textFieldWithString(&ns(""), mtm);
            field.setPlaceholderString(Some(&ns(placeholder)));
            field
                .widthAnchor()
                .constraintEqualToConstant(FIELD_WIDTH)
                .setActive(true);
            field
        };
        let field = text_field("git.example.com");
        let api = text_field("");
        api.setIdentifier(Some(&ns(API_FIELD)));
        let service = NSPopUpButton::new(mtm);
        for kind in Kind::ALL {
            service.addItemWithTitle(&ns(kind.name()));
        }
        service.selectItemAtIndex(1);
        let rows: [(&str, &NSControl); 3] = [(t("Host"), &field), (t("Dienst"), &service), (t("API-Host"), &api)];
        let accessory = titled_controls(mtm, &rows);
        let this = self.retain();
        Alert::new(mtm, t("CI-Host hinzufügen"))
            .informative(&format!(
                "{}\n\n{}",
                t("Der Host, mit Port und Pfad, wo der Dienst sie braucht, etwa „code.example.com:8443/gitlab“."),
                t("Nennen deine Remotes einen SSH-Alias, gib als API-Host den echten Namen an; sonst bleibt das Feld leer."),
            ))
            .button(t("Hinzufügen"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .accessory(&accessory)
            .focus(&field)
            .sheet(&window, move |response| {
                if !first(response) {
                    return;
                }
                let chosen = usize::try_from(service.indexOfSelectedItem()).ok();
                let Some(kind) = chosen.and_then(|index| Kind::ALL.get(index)) else {
                    return;
                };
                this.add_rule(&field.stringValue().to_string(), *kind, &api.stringValue().to_string());
            });
    }

    /// The rows of either table, which tells which it is.
    fn table_rows() -> TableRows<Self> {
        form::text_rows(
            |me: &Self, table| me.rows(me.list_of(table)).len(),
            |me, table, row, column| me.rows(me.list_of(table)).into_iter().nth(row)?.get(column).cloned(),
        )
        .on_selection(Self::update_buttons)
    }

    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let hosts_columns = [(t("Host"), 320.0), (t("Dienst"), 0.0)];
        let (hosts, hosts_scroll) = form::table(mtm, self, Self::table_rows(), &hosts_columns, TABLE_HEIGHT);
        let apps_columns = [(t("Host"), 320.0), (t("App-ID"), 0.0)];
        let (apps, apps_scroll) = form::table(mtm, self, Self::table_rows(), &apps_columns, TABLE_HEIGHT);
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

/// `rows` of a title and its control, one under the other, sized to fit.
fn titled_controls(mtm: MainThreadMarker, rows: &[(&str, &NSControl)]) -> Retained<NSGridView> {
    let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
    grid.setRowSpacing(space::M);
    grid.setColumnSpacing(space::M);
    grid.setRowAlignment(NSGridRowAlignment::FirstBaseline);
    grid.columnAtIndex(0).setXPlacement(NSGridCellPlacement::Trailing);
    for (title, control) in rows {
        let title = label(mtm, title);
        set_title_element(control, &title);
        let cells: [&NSView; 2] = [&title, control];
        grid.addRowWithViews(&NSArray::from_slice(&cells));
    }
    grid.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), grid.fittingSize()));
    grid
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
