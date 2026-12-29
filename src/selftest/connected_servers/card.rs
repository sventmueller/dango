//! The question whether another server may work here, as the thread of its server shows it: a replayed thread asks it in
//! the words of that server, as the test has no second one.

use objc2_app_kit::{NSTextView, NSView};
use serde_json::json;
use splat_i18n::{t, tf};

use super::{LINUX, Project, SCENARIO, check, give_up, grants, snapshot, texts_of, wait_until};

const TEXT: &str = "Fix the failing test in src/export.rs and commit nothing.";

pub(super) fn shown(project: Project) {
    let Some(tab) = ide_ui_agent::probe::open_replay(&*project) else {
        return give_up(SCENARIO, "an AI tab opens");
    };
    let title = tf(
        "{} möchte auf diesem Mac einen Thread mit {} im Projekt „{}“ starten.",
        &[LINUX, "Claude", "backend"],
    );
    let detail = t(
        "Der Agent bekommt genau diesen Text und arbeitet im Modus, der hier für ihn eingestellt ist. Dauerhafte Freigaben des Projekts und seine eigenen Einstellungen gelten für ihn nicht.",
    );
    let asks = json!({"type": "control_request", "request_id": "app-request-1", "request": {
        "subtype": "can_use_tool", "tool_name": "work_on_server", "title": title, "description": detail,
        "input": {"command": TEXT}, "permission_suggestions": [], "tool_use_id": ""}});
    ide_ui_agent::probe::tab(&tab).feed(&asks.to_string());
    let asking = tab.clone();
    wait_until(
        move || ide_ui_agent::probe::timeline(&asking).pinned().0 == 1,
        move |pinned| {
            let texts = texts_of(Some(tab.root()));
            let says = |words: &str| texts.iter().any(|text| text.contains(words));
            check(
                "the card names the other server first and shows its whole text",
                pinned && says(&title) && is_shown_whole(&tab.root()),
                format!("{texts:?}"),
            );
            let buttons = ide_ui_agent::probe::timeline(&tab).last_card_buttons();
            let allows = buttons.iter().filter(|title| **title == t("Einmal erlauben")).count();
            check(
                "work is allowed once and never for good",
                allows == 1 && !buttons.iter().any(|title| title.contains(t("Immer erlauben"))),
                format!("{buttons:?}"),
            );
            if let Some(window) = project.window() {
                snapshot(&window, "connected-servers-card");
            }
            if let Some(id) = project.tabs().with_key(&tab.tab_key()) {
                project.tabs().close(id);
            }
            grants::shown();
        },
    );
}

/// Whether a text view below `view` holds [`TEXT`]; the card draws it in one, unlike its labels.
fn is_shown_whole(view: &NSView) -> bool {
    match view.downcast_ref::<NSTextView>() {
        Some(text) => text.string().to_string() == TEXT,
        None => view.subviews().iter().any(|child| is_shown_whole(&child)),
    }
}
