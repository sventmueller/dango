//! The steps of the `connectors` scenario for a database: the sheet for a PostgreSQL server, an SQLite file that connects,
//! and an automation that reads it only with a statement the user wrote.

use objc2::sel;
use objc2_app_kit::NSPopUpButton;
use splat_i18n::t;

use super::super::helpers::wait_until;
use super::super::settings_general::act;
use super::super::window_commands::type_into;
use super::super::{check, drawn_snapshot, give_up, snapshot};
use super::automation::has;
use super::own::{holds, picture};
use super::{MODEL, Project, SCENARIO, field_called, find, on_sheet, page, press, sheet, sheet_says, texts_of};
use crate::automation as panel;
use crate::util::ns;

/// A database with one table of two orders.
const SHOP: &[u8] = include_bytes!("shop.sqlite");
const FILE: &str = "shop.sqlite";
const NAME: &str = "Bestellungen zusammenfassen";
const STATEMENT: &str = "SELECT customer, total\nFROM orders\nORDER BY total DESC";

fn fill(name: &str, value: &str) -> bool {
    let field = on_sheet().and_then(|view| field_called(&view, name));
    if let Some(field) = &field {
        type_into(field, value);
    }
    field.is_some()
}

/// Looks at the sheet for a server, connects a file and goes on with `then`.
pub(super) fn run(project: &Project, then: impl FnOnce() + 'static) {
    let project = project.clone();
    press(page(), sel!(ideConnectorsBack:), "");
    wait_until(
        || press(page(), sel!(ideConnectorsDatabase:), "").is_some(),
        move |offered| {
            if !offered {
                return give_up(SCENARIO, "the page offers to connect a database");
            }
            server();
            file(project, then);
        },
    );
}

fn server() {
    let port = format!("{}, {}", t("Datenbankserver"), t("Port"));
    let is_usual = holds(&port, "5432");
    press(on_sheet(), sel!(ideConnectGo:), "");
    check(
        "a server without an address is refused in the sheet, which knows the usual port",
        is_usual && sheet_says(t("Gib den Datenbankserver ein.")),
        format!("{:?}", texts_of(on_sheet())),
    );
    let filled = [
        (t("Datenbankserver"), "db.example.com"),
        (t("Datenbank"), "shop"),
        (t("Benutzername"), "reader"),
    ]
    .iter()
    .all(|(name, value)| fill(name, value));
    check(
        "typing takes the reason away and names who gets the password",
        filled && !sheet_says(t("Gib den Datenbankserver ein.")) && sheet_says("an db.example.com"),
        format!("{:?}", texts_of(on_sheet())),
    );
    picture("connectors-database-postgres");
}

fn file(project: Project, then: impl FnOnce() + 'static) {
    let place = ide_core::paths::home().join(FILE);
    let written = std::fs::write(&place, SHOP).is_ok();
    let engine = find(on_sheet(), sel!(ideConnectWay:), t("Art"));
    let Some(engine) = engine.and_then(|engine| engine.downcast::<NSPopUpButton>().ok()) else {
        return give_up(SCENARIO, "the sheet offers the kinds of databases");
    };
    engine.selectItemWithTitle(&ns("SQLite"));
    act(&engine);
    let typed = fill(t("Datei"), &place.display().to_string());
    check(
        "a file of this Mac can be typed or picked",
        written && typed && find(on_sheet(), sel!(ideConnectFile:), "").is_some(),
        format!("{:?}", texts_of(on_sheet())),
    );
    picture("connectors-database-sqlite");
    press(on_sheet(), sel!(ideConnectGo:), "");
    wait_until(
        || sheet_says(t("Verbunden. Agenten können den Dienst ab sofort nutzen.")),
        move |connected| {
            let said = texts_of(on_sheet());
            check("a database in a file connects", connected, format!("{said:?}"));
            press(on_sheet(), sel!(ideConnectGo:), "");
            wait_until(
                || has(&texts_of(page()), t("Daten abfragen")) && sheet().is_none(),
                move |looked| detail(project, looked, then),
            );
        },
    );
}

fn detail(project: Project, looked: bool, then: impl FnOnce() + 'static) {
    let texts = texts_of(page());
    let writes = texts.iter().any(|text| text == t("Daten ändern"));
    check(
        "a database lists its actions in the user's words, none that changes it, and calls nothing unchecked",
        looked && has(&texts, t("Tabellen auflisten")) && !writes && !has(&texts, t("Nicht geprüft")),
        format!("{texts:?}"),
    );
    if let Some(window) = super::settings_window() {
        snapshot(&window, "connectors-database-detail");
    }
    panel::add(&project);
    let seen = project.clone();
    wait_until(
        move || panel::is_filled(&seen),
        move |_| {
            panel::fill_connected(&project, NAME, "Fasse die Bestellungen zusammen.");
            let seen = project.clone();
            wait_until(
                move || panel::knows_services(&seen),
                move |_| {
                    panel::pick_model(&project, MODEL);
                    panel::add_use(&project, false);
                    panel::pick_connection(&project, FILE);
                    let seen = project.clone();
                    wait_until(
                        move || panel::pick_action(&seen, "query"),
                        move |offered| source(&project, offered, then),
                    );
                },
            );
        },
    );
}

fn source(project: &Project, offered: bool, then: impl FnOnce() + 'static) {
    panel::finish_use(project);
    let texts = texts_of(panel::use_sheet(project).and_then(|sheet| sheet.contentView()));
    let why = t("Leg die SQL-Anweisung fest. In einer Automation darf der Agent sie nicht selbst schreiben.");
    check(
        "a source that reads a database is refused without a statement of the user's",
        offered && has(&texts, why),
        format!("{texts:?}"),
    );
    panel::type_argument(project, "sql", STATEMENT);
    if let Some(sheet) = panel::use_sheet(project) {
        drawn_snapshot(&sheet, "automation-statement-sheet");
    }
    panel::finish_use(project);
    let texts = panel::tab_texts(project);
    check(
        "the tab lists the statement on one line",
        panel::use_sheet(project).is_none() && has(&texts, "SELECT customer, total FROM orders"),
        format!("{texts:?}"),
    );
    panel::save(project);
    let seen = project.clone();
    wait_until(
        move || has(&panel::panel_texts(&seen), NAME),
        move |kept| {
            check("the server keeps an automation that reads a database", kept, "");
            then();
        },
    );
}
