//! The views of the `lsp` scenario after its diagnostics: the Problems panel lists the type error under its file
//! (E369), the other places of the symbol at the resting caret are marked as read or written (E370), and rust-analyzer's
//! code lens counting the implementations stands above `struct Unit` (E372).

use crate::window::Panel;

use super::check;
use super::lsp::{ANSWER, Waited, main_view, offset_of, poll, project_window, put_cursor};

fn picture(name: &str) {
    if let Some(window) = project_window().and_then(|c| c.window()) {
        super::snapshot(&window, name);
    }
}

/// Whether the Problems panel lists the type error under main.rs.
fn lists_type_error() -> bool {
    project_window()
        .and_then(|c| crate::probe::problems_shown(&c))
        .is_some_and(|shown| {
            shown.files.iter().any(|(file, messages)| {
                file.ends_with("main.rs") && messages.iter().any(|m| m.contains("mismatched") || m.contains("E0308"))
            })
        })
}

/// Runs the steps, then `then`.
pub(super) fn run(then: fn()) {
    let Some(controller) = project_window() else {
        return then();
    };
    let before = controller.sidebar().shown_panel();
    controller.sidebar().activate_panel(Panel::Problems);
    poll(ANSWER, lists_type_error, move |waited| problems(waited, before, then));
}

fn problems(waited: Waited, before: Option<Panel>, then: fn()) {
    let shown = project_window().and_then(|c| crate::probe::problems_shown(&c));
    check(
        "the Problems panel lists the type error under its file, with the errors counted",
        waited.ok
            && shown
                .as_ref()
                .is_some_and(|s| s.rows >= 2 && s.counts.first().is_some_and(|n| n != "0")),
        format!("{waited}: {shown:?}"),
    );
    picture("lsp-problems");
    if let Some(controller) = project_window() {
        controller.sidebar().activate_panel(before.unwrap_or(Panel::Files));
        let symbols = crate::probe::shown_symbols(&controller);
        check(
            "the Problems symbol stays above the settings while there are errors, with its panel closed",
            symbols.contains(&Panel::Problems),
            format!("{symbols:?}"),
        );
    }
    let Some(view) = main_view() else { return then() };
    let Some(at) = offset_of(&view, "total", 0, 1) else {
        return then();
    };
    put_cursor(&view, at);
    poll(
        ANSWER,
        || main_view().is_some_and(|v| ide_ui_lsp::probe::occurrences_shown(&*v).len() >= 2),
        move |waited| highlighted(waited, then),
    );
}

fn highlighted(waited: Waited, then: fn()) {
    let Some(view) = main_view() else { return then() };
    let places = ide_ui_lsp::probe::occurrences_shown(&*view);
    let text = view.document().text().to_string();
    let units: Vec<u16> = text.encode_utf16().collect();
    let words: Vec<(String, bool)> = places
        .iter()
        .map(|(range, write)| {
            let word = units
                .get(range.clone())
                .map(String::from_utf16_lossy)
                .unwrap_or_default();
            (word, *write)
        })
        .collect();
    check(
        "the places of the symbol at the resting caret are marked",
        waited.ok && words.iter().all(|(word, _)| word == "total"),
        format!("{waited}: {words:?}"),
    );
    check(
        "the binding is marked as written and the use as read, in two tones",
        words.iter().any(|(_, write)| *write) && words.iter().any(|(_, write)| !*write),
        format!("{words:?}"),
    );
    picture("lsp-highlights");
    let struct_line = text
        .lines()
        .position(|line| line.starts_with("struct Unit"))
        .unwrap_or(0);
    poll(
        ANSWER,
        move || {
            main_view().is_some_and(|v| {
                ide_ui_editor::probe::lens_rows(&v)
                    .iter()
                    .any(|(line, _)| *line == struct_line)
            })
        },
        move |waited| lensed(waited, struct_line, then),
    );
}

fn lensed(waited: Waited, struct_line: usize, then: fn()) {
    let rows = main_view()
        .map(|v| ide_ui_editor::probe::lens_rows(&v))
        .unwrap_or_default();
    check(
        "rust-analyzer's code lens counting the implementations stands above the struct",
        waited.ok
            && rows
                .iter()
                .any(|(line, titles)| *line == struct_line && titles.iter().any(|t| t.contains("implementation"))),
        format!("{waited}: {rows:?}"),
    );
    picture("lsp-code-lens");
    // The colour check that follows reads the ink of `total`, which the marks of its places would tint.
    if let Some(view) = main_view() {
        put_cursor(&view, view.document().text().len_utf16());
    }
    then();
}
