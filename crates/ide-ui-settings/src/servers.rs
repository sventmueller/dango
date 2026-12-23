//! The language servers tab of the settings (E10): where this Mac has the server of each built-in language, and the
//! servers the user sets up for further languages or in place of a built-in one. Only the user sets these; a project
//! cannot (E22).

use std::cell::{OnceCell, RefCell};

use ide_core::settings::Settings;
use ide_lsp::CustomServer;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::source::TableRows;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSLayoutAttribute, NSStackView, NSTableView, NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::{form, list_bar};
use crate::model::servers::{custom_rows, custom_server, with_server};
use crate::model::without;
use ide_ui_common::util::{guarded, ns};
use ide_ui_lsp::LANGUAGE_SERVERS;

const BUILT_IN_HEIGHT: f64 = 190.0;
const CUSTOM_HEIGHT: f64 = 110.0;

pub(crate) struct ServersIvars {
    /// The built-in languages with where their server is, once the survey came back.
    found: RefCell<Vec<(String, String)>>,
    custom: RefCell<Vec<CustomServer>>,
    views: OnceCell<Views>,
}

struct Views {
    built_in: Retained<NSTableView>,
    custom: Retained<NSTableView>,
    remove: Retained<NSButton>,
    problem: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ServersSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServersSettings"]
    #[ivars = ServersIvars]
    pub(crate) struct ServersSettings;

    unsafe impl NSObjectProtocol for ServersSettings {}

    impl ServersSettings {
        #[unsafe(method(ideAddLanguageServer:))]
        fn add_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask());
        }

        #[unsafe(method(ideRemoveLanguageServer:))]
        fn remove_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.remove_selected());
        }
    }
);

/// Where the built-in languages' servers are, as a survey found them; an open settings window shows it.
fn servers_found(lines: Vec<(String, String)>) {
    if let Some(shown) = crate::host::host().state().shown() {
        shown.servers_found(lines);
    }
}

impl ServersSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<ServersSettings> {
        let this = Self::alloc(mtm).set_ivars(ServersIvars {
            found: RefCell::new(Vec::new()),
            custom: RefCell::new(Vec::new()),
            views: OnceCell::new(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<ServersSettings> = unsafe { msg_send![super(this), init] };
        this.read();
        this
    }

    /// Reads the user's servers again and looks anew for the built-in ones, which may have been installed meanwhile.
    pub(crate) fn reload(&self) {
        self.read();
        if let Some(views) = self.ivars().views.get() {
            views.custom.reloadData();
        }
        self.update_buttons();
        ide_ui_lsp::survey(servers_found);
    }

    /// The built-in languages and where their servers are, from a survey that came back.
    pub(crate) fn found(&self, lines: Vec<(String, String)>) {
        *self.ivars().found.borrow_mut() = lines;
        if let Some(views) = self.ivars().views.get() {
            views.built_in.reloadData();
        }
    }

    fn read(&self) {
        *self.ivars().custom.borrow_mut() = Settings::load_user().get(&LANGUAGE_SERVERS);
    }

    fn is_custom(&self, table: &NSTableView) -> bool {
        self.ivars()
            .views
            .get()
            .is_some_and(|views| std::ptr::eq(table, &*views.custom))
    }

    /// The rows of the user's servers or of the built-in languages, as their table shows them.
    pub(crate) fn rows(&self, custom: bool) -> Vec<Vec<String>> {
        if !custom {
            return self
                .ivars()
                .found
                .borrow()
                .iter()
                .map(|(language, server)| vec![language.clone(), server.clone()])
                .collect();
        }
        custom_rows(&self.ivars().custom.borrow())
    }

    fn update_buttons(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        views.remove.setEnabled(views.custom.selectedRow() >= 0);
    }

    fn set_problem(&self, problem: Option<&str>) {
        let Some(views) = self.ivars().views.get() else { return };
        views.problem.setStringValue(&ns(problem.unwrap_or("")));
        form::show(&views.problem, problem.is_some());
    }

    fn change(&self, change: impl FnOnce(Vec<CustomServer>) -> Vec<CustomServer>) {
        let mut settings = Settings::load_user();
        let servers = change(settings.get(&LANGUAGE_SERVERS));
        ide_ui_common::unsaved::kept("saving the language servers", settings.set(&LANGUAGE_SERVERS, &servers));
        self.read();
        if let Some(views) = self.ivars().views.get() {
            views.custom.reloadData();
        }
        self.update_buttons();
        ide_ui_lsp::servers_changed();
    }

    fn remove_selected(&self) {
        let Some(views) = self.ivars().views.get() else { return };
        let Ok(row) = usize::try_from(views.custom.selectedRow()) else {
            return;
        };
        let server = self.ivars().custom.borrow().get(row).cloned();
        if let Some(server) = server {
            self.change(|servers| without(servers, &server));
        }
    }

    /// Keeps the server `name` for `extensions`, started by `command`, in place of one of the same name; else says
    /// what is missing.
    fn add(&self, name: &str, extensions: &str, command: &str) {
        let Some(server) = custom_server(name, extensions, command) else {
            self.set_problem(Some(t("Name, Dateiendungen und Befehl sind nötig.")));
            return;
        };
        self.set_problem(None);
        self.change(|servers| with_server(&servers, server));
    }

    /// The sheet that asks for a server's name, extensions and command.
    fn ask(&self) {
        let Some(window) = self.ivars().views.get().and_then(|v| v.custom.window()) else {
            return;
        };
        let mtm = self.mtm();
        let field = |placeholder: &str| {
            let field = NSTextField::textFieldWithString(&ns(""), mtm);
            field.setPlaceholderString(Some(&ns(placeholder)));
            field.widthAnchor().constraintEqualToConstant(300.0).setActive(true);
            field
        };
        let (name, extensions, command) = (field(t("Name")), field(t("Dateiendungen")), field(t("Befehl")));
        let accessory = NSStackView::new(mtm);
        accessory.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        accessory.setAlignment(NSLayoutAttribute::Leading);
        accessory.setSpacing(ide_ui_common::style::space::M);
        for view in [&name, &extensions, &command] {
            accessory.addArrangedSubview(view);
        }
        accessory.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(300.0, 88.0)));
        let this = self.retain();
        let informative = t(
            "Etwa „Elixir“, „ex, exs“ und „elixir-ls“. Der Befehl ist ein Programm auf dem PATH der Login-Shell oder ein Pfad, gefolgt von seinen Argumenten.",
        );
        Alert::new(mtm, t("Sprachserver hinzufügen"))
            .informative(informative)
            .button(t("Hinzufügen"), Role::Plain)
            .button(t("Abbrechen"), Role::Plain)
            .accessory(&accessory)
            .focus(&name)
            .sheet(&window, move |response| {
                if first(response) {
                    this.add(
                        &name.stringValue().to_string(),
                        &extensions.stringValue().to_string(),
                        &command.stringValue().to_string(),
                    );
                }
            });
    }

    /// The rows of either table, which tells which it is.
    fn table_rows() -> TableRows<Self> {
        form::text_rows(
            |me: &Self, table| me.rows(me.is_custom(table)).len(),
            |me, table, row, column| me.rows(me.is_custom(table)).into_iter().nth(row)?.get(column).cloned(),
        )
        .on_selection(Self::update_buttons)
    }

    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let (built_in, built_in_scroll) = form::table(
            mtm,
            self,
            Self::table_rows(),
            &[(t("Sprache"), 110.0), (t("Server"), 400.0)],
            BUILT_IN_HEIGHT,
        );
        let (custom, custom_scroll) = form::table(
            mtm,
            self,
            Self::table_rows(),
            &[(t("Name"), 110.0), (t("Dateiendungen"), 120.0), (t("Befehl"), 280.0)],
            CUSTOM_HEIGHT,
        );
        let add = list_bar::button(
            mtm,
            true,
            t("Sprachserver hinzufügen"),
            self,
            sel!(ideAddLanguageServer:),
        );
        let remove = list_bar::button(
            mtm,
            false,
            t("Sprachserver entfernen"),
            self,
            sel!(ideRemoveLanguageServer:),
        );
        let problem = form::problem(mtm);
        let views: [Retained<NSView>; 8] = [
            form::heading(mtm, t("Eingebaute Sprachserver")),
            form::note(
                mtm,
                t(
                    "Wo die App den Server jeder Sprache auf diesem Mac findet. Ein Server startet erst, wenn ein Editor eine Datei seiner Sprache in einem vertrauten Ordner öffnet.",
                ),
            ),
            built_in_scroll,
            form::heading(mtm, t("Eigene Sprachserver")),
            form::note(
                mtm,
                t(
                    "Für weitere Sprachen oder statt eines eingebauten Servers: Dateien mit diesen Endungen gehen an den Befehl, der den Server über Standardein- und -ausgabe startet.",
                ),
            ),
            custom_scroll,
            list_bar::bar(mtm, &[&add, &remove], &[]),
            problem.clone().into_super().into_super(),
        ];
        let stack = form::stack(mtm, &views);
        let _ = self.ivars().views.set(Views {
            built_in,
            custom,
            remove,
            problem,
        });
        self.update_buttons();
        form::page(mtm, &stack)
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
