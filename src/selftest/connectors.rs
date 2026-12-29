//! The `connectors` scenario (docs/phase-42.md): the settings' page of connectors lists what the server knows and what
//! Claude has set up, takes the latter over through the sheet, shows its actions, lets one read, asks before it parts
//! from it, sets up a model of the server, an automation that uses both, a feed, a database and an automation from a template, says why a service of the user's own cannot be connected, and keeps off every service of the web.

mod automation;
mod database;
mod hold;
mod own;
mod template;

use std::path::Path;

use ide_connectors::wire::Step;
use ide_ui_settings::probe::{CONNECTORS_TAB, page_view, select_page, window as settings_window};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSAlertFirstButtonReturn, NSAppearance, NSAppearanceCustomization, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameDarkAqua, NSControl, NSPopUpButton, NSTextField, NSView, NSWindow,
};
use serde_json::json;
use splat_i18n::{t, tf};

use super::helpers::{self, answer_alert_saying, no_alert, wait_until};
use super::settings_general::{act, controls};
use super::{check, drawn_snapshot, finish, give_up, snapshot};
use crate::util::ns;

type Project = Retained<crate::window::WindowController>;

const SCENARIO: &str = "connectors";
/// A service that runs on this Mac: it reads a note and writes one.
const PROGRAM: &str = include_str!("connectors/notes.py");
const SERVICE: &str = "Notizen";
/// Another one, whose name is longer than its row in the narrowest window.
const LONG: &str = "Dokumentenablage der Softwareentwicklung mit Freigabeverfahren und Aufbewahrungsfristen";

pub(crate) fn run() {
    let home = ide_core::paths::home();
    let program = home.join("notes.py");
    let set_up = json!({"mcpServers": {
        SERVICE: {"command": "python3", "args": [program.display().to_string()]},
        LONG: {"command": "python3", "args": [home.join("elsewhere.py").display().to_string()]},
    }});
    let written =
        std::fs::write(&program, PROGRAM).and_then(|()| std::fs::write(home.join(".claude.json"), set_up.to_string()));
    if written.is_err() {
        return give_up(SCENARIO, "the service is written");
    }
    let files = [("notes.txt", "Notes\n")];
    helpers::open_project(SCENARIO, "connectors-project", &files, |project| {
        let Some(mtm) = MainThreadMarker::new() else { return };
        ide_ui_settings::show(crate::window::app().settings(), mtm);
        select_page(CONNECTORS_TAB);
        wait_until(
            || says("Sentry") && says(SERVICE),
            move |listed| {
                check(
                    "the page lists what the server knows and what Claude has set up",
                    listed,
                    format!("{:?}", texts()),
                );
                pictures("connectors-list");
                adopt(project);
            },
        );
    });
}

fn page() -> Option<Retained<NSView>> {
    page_view(CONNECTORS_TAB)
}

pub(super) fn texts_of(view: Option<Retained<NSView>>) -> Vec<String> {
    let mut texts = Vec::new();
    if let Some(view) = view {
        helpers::texts_in(&view, &mut texts);
    }
    texts
}

fn texts() -> Vec<String> {
    texts_of(page())
}

fn says(words: &str) -> bool {
    texts().iter().any(|text| text.contains(words))
}

pub(super) fn sheet() -> Option<Retained<NSWindow>> {
    settings_window()?.attachedSheet()
}

fn sheet_says(words: &str) -> bool {
    let view = sheet().and_then(|sheet| sheet.contentView());
    texts_of(view).iter().any(|text| text.contains(words))
}

/// Clicks the control in `view` that sends `action`, the one whose label for VoiceOver holds `of` where several do.
pub(super) fn press(view: Option<Retained<NSView>>, action: Sel, of: &str) -> Option<Retained<NSControl>> {
    let control = find(view, action, of)?;
    act(&control);
    Some(control)
}

pub(super) fn find(view: Option<Retained<NSView>>, action: Sel, of: &str) -> Option<Retained<NSControl>> {
    use objc2_app_kit::NSAccessibility;
    let mut found = Vec::new();
    controls(&*view?, &mut found);
    found.into_iter().find(|control| {
        let label = control.accessibilityLabel().map(|label| label.to_string());
        control.action() == Some(action) && label.unwrap_or_default().contains(of)
    })
}

fn on_sheet() -> Option<Retained<NSView>> {
    sheet()?.contentView()
}

/// The settings window as it is, dark, with more contrast and in the narrowest window.
pub(super) fn pictures(name: &str) {
    let Some(window) = settings_window() else { return };
    snapshot(&window, name);
    // SAFETY: The appearance names are constants AppKit defines for the life of the process.
    let looks = unsafe {
        [
            ("dark", NSAppearanceNameDarkAqua),
            ("contrast", NSAppearanceNameAccessibilityHighContrastAqua),
        ]
    };
    for (look, appearance) in looks {
        window.setAppearance(NSAppearance::appearanceNamed(appearance).as_deref());
        snapshot(&window, &format!("{name}-{look}"));
    }
    window.setAppearance(None);
    let wide = window.frame();
    window.setContentSize(window.contentMinSize());
    snapshot(&window, &format!("{name}-narrow"));
    window.setFrame_display(wide, true);
}

fn adopt(project: Project) {
    press(page(), sel!(ideConnectorsAdopt:), SERVICE);
    let shown = sheet_says(&tf("{} übernehmen", &[SERVICE]));
    check("taking a service over asks in a sheet first", shown, "");
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connectors-adopt");
    }
    press(on_sheet(), sel!(ideConnectGo:), "");
    wait_until(
        || sheet_says(t("Verbunden. Agenten können den Dienst ab sofort nutzen.")),
        move |connected| {
            let said = texts_of(on_sheet());
            check("the sheet says that it is connected", connected, format!("{said:?}"));
            if let Some(sheet) = sheet() {
                drawn_snapshot(&sheet, "connectors-connected");
            }
            press(on_sheet(), sel!(ideConnectGo:), "");
            wait_until(|| says("Notiz schreiben"), move |looked| look(project, looked));
        },
    );
}

fn look(project: Project, looked: bool) {
    check(
        "the view of the connection lists its actions",
        looked && says("Notiz lesen") && sheet().is_none(),
        format!("{:?}", texts()),
    );
    pictures("connectors-detail");
    let menu = find(page(), sel!(ideConnectorsSetting:), "");
    let menu = menu.and_then(|control| control.downcast::<NSPopUpButton>().ok());
    let Some(menu) = menu else {
        return give_up(SCENARIO, "an action has a menu");
    };
    let asks = menu
        .titleOfSelectedItem()
        .is_some_and(|title| title.to_string() == t("Fragen"));
    check("an action nobody judged asks each time", asks, "");
    menu.selectItemAtIndex(0);
    act(&menu);
    wait_until(
        || kept_setting().is_some_and(|text| text.contains("reads")),
        move |kept| {
            check("the server keeps that the action only reads", kept, "");
            press(page(), sel!(ideConnectorsBack:), "");
            wait_until(
                || says(t("Noch kein Modell eingerichtet.")),
                move |listed| add_model(project, listed),
            );
        },
    );
}

/// A model at an address of this Mac where nothing answers.
const MODEL: &str = "small-1";

fn add_model(project: Project, listed: bool) {
    check("the page has a section for the models of the server", listed, "");
    press(page(), sel!(ideConnectorsModelAdd:), "");
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connectors-model-service");
    }
    let kind = find(on_sheet(), sel!(ideModelSheetKind:), "").and_then(|kind| kind.downcast::<NSPopUpButton>().ok());
    if let Some(kind) = kind {
        kind.selectItemWithTitle(&ns("Ollama"));
        act(&kind);
    }
    press(on_sheet(), sel!(ideModelSheetSave:), "");
    let words = t("Gib den Namen des Modells ein, wie der Dienst ihn schreibt.");
    check("a model without a name is refused in the sheet", sheet_says(words), "");
    let field = |name: &str| on_sheet().and_then(|view| field_called(&view, name));
    let (Some(address), Some(model)) = (field(t("Adresse")), field(t("Modell"))) else {
        return give_up(SCENARIO, "the sheet asks for an address and a model");
    };
    let usual = address.stringValue().to_string();
    check(
        "a local service brings its usual address",
        usual.contains("localhost"),
        usual,
    );
    address.setStringValue(&ns("http://127.0.0.1:9/v1"));
    model.setStringValue(&ns(MODEL));
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connectors-model-sheet");
    }
    press(on_sheet(), sel!(ideModelSheetSave:), "");
    wait_until(
        || sheet().is_none() && says(MODEL),
        move |kept| {
            check("the page lists the model", kept, format!("{:?}", texts()));
            press(page(), sel!(ideConnectorsModelCheck:), "");
            wait_until(
                || !says(t("Das Modell wird geprüft …")),
                move |answered| checked(project, answered),
            );
        },
    );
}

fn checked(project: Project, answered: bool) {
    let fits = says(t("Antwortet und kann Werkzeuge nutzen")) || says(t("Noch nicht geprüft"));
    check(
        "a model that does not answer says why",
        answered && !fits,
        format!("{:?}", texts()),
    );
    if let Some(add) = find(page(), sel!(ideConnectorsModelAdd:), "") {
        add.scrollRectToVisible(add.bounds());
    }
    pictures("connectors-models");
    let next = project.clone();
    automation::run(&project, move || {
        own::run(move || {
            let after = next.clone();
            database::run(&next, move || template::run(&after, end));
        });
    });
}

/// Back at the service the scenario began with, held by the block list and then parted from.
fn end() {
    press(page(), sel!(ideConnectorsBack:), "");
    hold::pictures(sel!(ideConnectorsLook:), "");
    press(page(), sel!(ideConnectorsLook:), SERVICE);
    wait_until(
        || says("Notiz schreiben"),
        |_| {
            hold::pictures(sel!(ideConnectorsDisconnect:), "-detail");
            part();
        },
    );
}

/// What the server's own file holds of the connections.
fn kept_setting() -> Option<String> {
    fn find(folder: &Path, depth: usize) -> Option<String> {
        let entries = std::fs::read_dir(folder).ok()?;
        entries.flatten().find_map(|entry| {
            let path = entry.path();
            if path.is_dir() {
                return (depth > 0).then(|| find(&path, depth - 1)).flatten();
            }
            let is_book = path.file_name().is_some_and(|name| name == "connections.json");
            is_book.then(|| std::fs::read_to_string(&path).ok()).flatten()
        })
    }
    find(&ide_core::paths::data_dir(), 3)
}

fn part() {
    answer_alert_saying(tf("„{}“ trennen?", &[SERVICE]), NSAlertFirstButtonReturn);
    press(page(), sel!(ideConnectorsDisconnect:), "");
    wait_until(
        || says("Sentry") && find(page(), sel!(ideConnectorsLook:), SERVICE).is_none() && no_alert(),
        |parted| {
            check(
                "parting from it takes it off the list",
                parted,
                format!("{:?}", texts()),
            );
            own();
        },
    );
}

/// One of the user's own at an address of the internet without https.
fn own() {
    press(page(), sel!(ideConnectorsOwn:), "");
    let field = on_sheet().and_then(|view| field_called(&view, t("Adresse")));
    let Some(field) = field else {
        return give_up(SCENARIO, "the sheet asks for an address");
    };
    field.setStringValue(&ns("http://service.example/mcp"));
    press(on_sheet(), sel!(ideConnectGo:), "");
    wait_until(
        || sheet_says("https://"),
        |refused| {
            check(
                "an address without https is refused in the sheet",
                refused,
                format!("{:?}", texts_of(on_sheet())),
            );
            if let Some(sheet) = sheet() {
                drawn_snapshot(&sheet, "connectors-own");
            }
            press(on_sheet(), sel!(ideConnectCancel:), "");
            press(page(), sel!(ideConnectorsConnect:), "Linear");
            if let Some(sheet) = sheet() {
                drawn_snapshot(&sheet, "connectors-linear");
            }
            own_app();
            press(on_sheet(), sel!(ideConnectCancel:), "");
            check("cancelling closes the sheet", sheet().is_none(), "");
            finish(SCENARIO);
        },
    );
}

/// A service that signs users in only for apps it knows asks for one of the user's own.
fn own_app() {
    let redirect = "http://127.0.0.1:47823/callback";
    let step = Step::Client {
        redirect: redirect.to_owned(),
        or_key: true,
    };
    let go = find(on_sheet(), sel!(ideConnectGo:), "");
    let taken = go.is_some_and(|go| ide_ui_connectors::probe::answer(&go, step));
    let asks = ["Client-ID", "Client-Secret", "Schlüssel"]
        .into_iter()
        .filter_map(|name| field_called(&*on_sheet()?, t(name)));
    let asked = asks.filter(|field| !field.isHiddenOrHasHiddenAncestor()).count();
    check(
        "a service that knows no app of its own accord asks for the user's",
        taken && asked == 3 && sheet_says(redirect),
        format!("{asked} fields, {:?}", texts_of(on_sheet())),
    );
    if let Some(sheet) = sheet() {
        drawn_snapshot(&sheet, "connectors-own-app");
    }
}

fn field_called(view: &NSView, name: &str) -> Option<Retained<NSTextField>> {
    use objc2_app_kit::NSAccessibility;
    let mut found = Vec::new();
    controls(view, &mut found);
    let fields = found
        .into_iter()
        .filter_map(|control| control.downcast::<NSTextField>().ok());
    let mut named = fields.filter(|field| field.isEditable());
    named.find(|field| {
        field
            .accessibilityLabel()
            .is_some_and(|label| label.to_string() == name)
    })
}
