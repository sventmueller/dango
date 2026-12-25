//! The step of the `agent` scenario for the AI tab's text size from the settings.

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{NAME, controller_of, picture, tab_of};
use super::{check, give_up, helpers};

/// The largest size the settings offer.
const LARGEST: f64 = 24.0;

/// The text size the settings hand over reaches the open AI tab at once, and the default gives it back as it was.
pub(super) fn run(root: PathBuf, key: AgentKey, then: impl FnOnce(PathBuf) + 'static) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    let (font, row) = ide_ui_agent::probe::tab(&tab).text_size_seen();
    let (title, head) = ide_ui_agent::probe::tab(&tab).header_size_seen();
    ide_ui_agent::set_text_size(18.0);
    let (larger_font, larger_row) = ide_ui_agent::probe::tab(&tab).text_size_seen();
    let (larger_title, larger_head) = ide_ui_agent::probe::tab(&tab).header_size_seen();
    ide_ui_agent::set_text_size(ide_ui_agent::CHAT_FONT_SIZE);
    let (back_font, back_row) = ide_ui_agent::probe::tab(&tab).text_size_seen();
    let back_head = ide_ui_agent::probe::tab(&tab).header_size_seen();
    check(
        "a larger text size reaches the open AI tab's head at once, and the default gives it back",
        same_size(larger_title, 18.0)
            && larger_head > head + 4.0
            && same_size(back_head.0, title)
            && same_size(back_head.1, head),
        format!("{title} pt, {head} high → {larger_title} pt, {larger_head} → {back_head:?}"),
    );
    check(
        "a larger text size reaches the open AI tab's composer and cards at once",
        same_size(larger_font, 18.0) && larger_row > row + 4.0,
        format!("{font} pt, last row {row:.1} → {larger_font} pt, {larger_row:.1}"),
    );
    check(
        "the default text size gives the AI tab back as it was",
        same_size(back_font, font) && same_size(back_row, row),
        format!("{font} pt, last row {row:.1} → {back_font} pt, {back_row:.1}"),
    );
    let symbols = move || tab_of(key).map_or_else(Vec::new, |t| ide_ui_agent::probe::tab(&t).header_symbol_heights());
    let small = symbols();
    let grown = move || {
        let large = symbols();
        check(
            "a larger text size reaches every symbol of the open AI tab's head at once",
            !small.is_empty() && small.iter().zip(&large).all(|(small, large)| *large > small * 1.5),
            format!("{small:?} → {large:?}"),
        );
    };
    at_largest(NAME, root, "agent-large-text", grown, then);
}

/// Every text of the open overlay grows with the text size at once, and the default gives each back.
pub(super) fn dialog(root: PathBuf, key: AgentKey, then: impl FnOnce(PathBuf) + 'static) {
    let points =
        move || tab_of(key).map_or_else(Default::default, |t| ide_ui_agent::probe::tab(&t).dialog_text_points());
    let before = points();
    let compared = move |factor: f64| {
        let after = points();
        let wrong: Vec<String> = before
            .iter()
            .filter(|(text, small)| {
                after
                    .get(*text)
                    .is_none_or(|large| (large - *small * factor).abs() > 0.1)
            })
            .map(|(text, small)| format!("\"{text}\" {small} → {:?}", after.get(text)))
            .collect();
        (
            before.len() > 5 && wrong.is_empty(),
            format!("{} texts; {}", before.len(), wrong.join("; ")),
        )
    };
    let grown = compared.clone();
    let check_grown = move || {
        let (ok, seen) = grown(LARGEST / ide_ui_agent::CHAT_FONT_SIZE);
        check(
            "a larger text size reaches every text of an open overlay at once",
            ok,
            seen,
        );
    };
    at_largest(
        "agent-dialogs",
        root,
        "agent-dialog-large-text",
        check_grown,
        move |root| {
            let (ok, seen) = compared(1.0);
            check("the default text size gives an open overlay back as it was", ok, seen);
            then(root);
        },
    );
}

/// Takes the picture `name` of the window of `root` at the largest text size and runs `seen`, then goes back to the
/// default and on with `then`.
fn at_largest(
    scenario: &'static str,
    root: PathBuf,
    name: &'static str,
    seen: impl FnOnce() + 'static,
    then: impl FnOnce(PathBuf) + 'static,
) {
    let Some(window) = controller_of(&root).and_then(|controller| controller.window()) else {
        return give_up(scenario, "the folder's window is open");
    };
    ide_ui_agent::set_text_size(LARGEST);
    helpers::wait_drawn(&window.clone(), move || {
        if let Some(controller) = controller_of(&root) {
            picture(&controller, name);
        }
        seen();
        ide_ui_agent::set_text_size(ide_ui_agent::CHAT_FONT_SIZE);
        helpers::wait_drawn(&window, move || then(root));
    });
}

fn same_size(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0
}
