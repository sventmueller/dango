//! The fields a database needs: which kind it is, where it is and who signs in, and whether agents may change it.

use ide_ui_common::build;
use ide_ui_common::style::space;
use ide_ui_common::util::{label, ns, set_action, set_label};
use ide_ui_settings::form;
use ide_ui_settings::form::sheet::FIELD;
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, Message, sel};
use objc2_app_kit::{
    NSButton, NSControl, NSModalResponseOK, NSOpenPanel, NSPopUpButton, NSStackView, NSTextField, NSView,
};
use splat_i18n::{t, tf};

use super::ConnectSheet;
use super::fields::{Way, field};
use crate::database::{Draft, Field, PORT};

pub(super) struct DatabaseFields {
    engine: Retained<NSPopUpButton>,
    host: Retained<NSTextField>,
    port: Retained<NSTextField>,
    host_view: Retained<NSStackView>,
    database: Retained<NSTextField>,
    user: Retained<NSTextField>,
    advice: Retained<NSTextField>,
    path: Retained<NSTextField>,
    /// Opens a panel for the file, which only a server on this Mac can read by the path the panel gives.
    choose: Option<Retained<NSButton>>,
    path_view: Retained<NSStackView>,
    writable: Retained<NSButton>,
    writable_view: Retained<NSStackView>,
}

fn path_view(
    mtm: MainThreadMarker,
    sheet: &ConnectSheet,
    path: &NSTextField,
) -> (Retained<NSStackView>, Option<Retained<NSButton>>) {
    let view = build::column(mtm, space::S, &[path]);
    if sheet.is_on_this_mac() {
        let choose = build::button(mtm, t("Auswählen …"), sheet, sel!(ideConnectFile:));
        set_label(&choose, Some(&format!("{}, {}", t("Auswählen …"), t("Datei"))));
        view.addArrangedSubview(&choose);
        return (view, Some(choose));
    }
    let about = tf("Der Pfad gilt auf {}.", &[&sheet.ivars().place]);
    view.addArrangedSubview(&form::note_field(mtm, &about, FIELD));
    (view, None)
}

impl DatabaseFields {
    pub(super) fn new(sheet: &ConnectSheet) -> DatabaseFields {
        let mtm = sheet.mtm();
        let engine = form::popup(mtm, (sheet, sel!(ideConnectWay:)), ["PostgreSQL", "SQLite"], 0);
        set_label(&engine, Some(t("Art")));
        let host = field(mtm, "", "db.example.com", t("Datenbankserver"));
        let port = NSTextField::textFieldWithString(&ns(PORT), mtm);
        set_label(&port, Some(&format!("{}, {}", t("Datenbankserver"), t("Port"))));
        build::fixed_width(&port, 56.0);
        let below = build::row(mtm, space::M, &[&label(mtm, t("Port")), &port]);
        let path = field(mtm, "", "/…/shop.db", t("Datei"));
        let (path_view, choose) = path_view(mtm, sheet, &path);
        let writable = build::checkbox(mtm, t("Agenten dürfen ändern"));
        set_action(&writable, sheet, sel!(ideConnectWritable:));
        let asks = t("In einem Thread wirst du vor jeder Änderung gefragt und siehst die ganze Anweisung.");
        let about = form::note_field(mtm, asks, FIELD);
        let fields = DatabaseFields {
            engine,
            host_view: build::column(mtm, space::S, &[&host, &below]),
            host,
            port,
            database: field(mtm, "", t("Name auf dem Server"), t("Datenbank")),
            user: field(mtm, "", "", t("Benutzername")),
            advice: form::note_field(
                mtm,
                t(
                    "Nimm am besten einen eigenen Datenbankbenutzer, der nur lesen darf. Eine reine Leseverbindung hält Funktionen nicht auf, die außerhalb der Datenbank wirken.",
                ),
                FIELD,
            ),
            path,
            choose,
            path_view,
            writable_view: build::column(mtm, space::XXS, &[&writable, &about]),
            writable,
        };
        for typed in [&fields.host, &fields.port, &fields.database, &fields.user, &fields.path] {
            // SAFETY: The sheet keeps the field, and the field its delegate as a zeroing weak reference.
            unsafe { typed.setDelegate(Some(sheet.as_field_delegate())) };
        }
        fields
    }

    pub(super) fn engine_view(&self) -> Retained<NSView> {
        self.engine.retain().into_super().into_super().into_super()
    }

    pub(super) fn host_view(&self) -> Retained<NSView> {
        self.host_view.retain().into_super()
    }

    pub(super) fn database_view(&self) -> Retained<NSView> {
        self.database.retain().into_super().into_super()
    }

    pub(super) fn user_view(&self) -> Retained<NSView> {
        self.user.retain().into_super().into_super()
    }

    pub(super) fn advice_view(&self) -> Retained<NSView> {
        self.advice.retain().into_super().into_super()
    }

    pub(super) fn path_view(&self) -> Retained<NSView> {
        self.path_view.retain().into_super()
    }

    pub(super) fn writable_view(&self) -> Retained<NSView> {
        self.writable_view.retain().into_super()
    }

    pub(super) fn way(&self) -> Way {
        if self.engine.indexOfSelectedItem() == 1 {
            Way::Sqlite
        } else {
            Way::Postgres
        }
    }

    pub(super) fn draft(&self) -> Draft {
        let text = |field: &NSTextField| field.stringValue().to_string();
        Draft {
            is_file: self.way() == Way::Sqlite,
            host: text(&self.host),
            port: text(&self.port),
            database: text(&self.database),
            user: text(&self.user),
            path: text(&self.path),
            writable: self.writable.state() != 0,
        }
    }

    pub(super) fn field(&self, field: Field) -> &NSTextField {
        match field {
            Field::Host => &self.host,
            Field::Port => &self.port,
            Field::Database => &self.database,
            Field::User => &self.user,
            Field::Path => &self.path,
        }
    }

    /// Has the user pick the file.
    pub(super) fn choose_file(&self) {
        let panel = NSOpenPanel::openPanel(self.path.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(false);
        panel.setMessage(Some(&ns(t("Wähle die Datei der SQLite-Datenbank."))));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        if let Some(path) = panel.URL().and_then(|url| url.path()) {
            self.path.setStringValue(&path);
        }
    }

    pub(super) fn enable(&self, on: bool) {
        let controls: [&NSControl; 7] = [
            &self.engine,
            &self.host,
            &self.port,
            &self.database,
            &self.user,
            &self.path,
            &self.writable,
        ];
        for control in controls {
            control.setEnabled(on);
        }
        if let Some(choose) = &self.choose {
            choose.setEnabled(on);
        }
    }
}

/// What agents may do with the database of `draft`, and when the user is asked.
pub(super) fn rights(draft: &Draft) -> &'static str {
    if draft.writable {
        t("Lesen: einmal je Projekt erlauben. Ändern und Senden: jedes Mal fragen.")
    } else {
        t("Lesen: einmal je Projekt erlauben.")
    }
}

/// Who gets what is read, and who the password.
pub(super) fn recipients(draft: &Draft) -> String {
    let host = draft.host.trim();
    if draft.is_file {
        t("Ergebnisse gehen an den Anbieter des Agenten, der sie liest.").to_owned()
    } else if host.is_empty() {
        t("Ergebnisse gehen an den Anbieter des Agenten, der sie liest. Das Passwort geht nur an den Datenbankserver.")
            .to_owned()
    } else {
        tf(
            "Ergebnisse gehen an den Anbieter des Agenten, der sie liest. Das Passwort geht nur an {}.",
            &[host],
        )
    }
}
