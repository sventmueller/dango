//! `/btw`: a question beside the conversation, answered in the overlay without joining the conversation. The tab
//! keeps the questions and answers, which the next question builds on.

use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::manage::Manage;
use super::model::Aside;
use super::{Open, answer, rows};
use crate::tab::AgentTab;
use ide_core::explain::Explained;

/// Shows the questions so far and asks `question` when there is one.
pub(super) fn fill(tab: &AgentTab, open: &Open, backend: &dyn Manage, question: &str) {
    if !super::needs_session(tab, open, backend) {
        return;
    }
    if question.is_empty() {
        show(tab, open, None);
    } else {
        ask(tab, open, backend, question);
    }
}

fn ask(tab: &AgentTab, open: &Open, backend: &dyn Manage, question: &str) {
    show(tab, open, Some(question));
    let before = tab.overlays.asides();
    backend.aside(
        question,
        &before,
        Box::new(answer(
            tab.mtm,
            open,
            |tab, open, result: Result<Aside, Explained>| match result {
                Ok(aside) => {
                    tab.overlays.add_aside(aside);
                    show(tab, open, None);
                }
                Err(why) => {
                    show(tab, open, None);
                    open.frame.set_problem(&why.0);
                }
            },
        )),
    );
}

/// The exchanges so far, `asking` while its answer is out, and the field for the next question.
fn show(tab: &AgentTab, open: &Open, asking: Option<&str>) {
    let mtm = tab.mtm;
    // What was asked just now is shown above; anything else in the field is the next question.
    let typed = if asking.is_some() {
        String::new()
    } else {
        open.text("question")
    };
    open.clear_fields();
    open.frame.set_notice(None);
    let mut views: Vec<Retained<NSView>> = Vec::new();
    let asides = tab.overlays.asides();
    if asides.is_empty() && asking.is_none() {
        views.push(rows::text(
            mtm,
            t("Eine Frage nebenbei: Der Agent antwortet hier, und weder Frage noch Antwort kommen in die Unterhaltung."),
        ));
    }
    // Questions are the user's own words, which the section headings' capitals would change.
    for aside in asides.iter() {
        views.push(rows::lines(mtm, rows::TEXT_WIDTH, &aside.question, true, &[]));
        views.push(rows::answer(mtm, &aside.answer));
        if let Some(note) = aside.note.as_deref().filter(|note| !note.is_empty()) {
            views.push(rows::text(mtm, note));
        }
    }
    drop(asides);
    if let Some(question) = asking {
        views.push(rows::lines(mtm, rows::TEXT_WIDTH, question, true, &[]));
        views.push(rows::waiting(mtm));
    }
    let field = rows::field_with(mtm, open, "question", t("Was möchtest du wissen?"), &typed);
    views.push(rows::labelled(mtm, t("Frage"), &field));
    open.frame.set_rows(&views);
    open.frame.scroll_to_end();
    if let Some(window) = field.window() {
        window.makeFirstResponder(Some(&field));
    }
    let send = rows::button(mtm, open, t("Senden"), |tab| {
        let Some(open) = tab.overlays.current() else {
            return;
        };
        let question = open.text("question");
        if question.is_empty() {
            return;
        }
        let backend = super::manage::of(tab);
        ask(tab, &open, &*backend, &question);
    });
    rows::confirms(&send);
    rows::block(&send, asking.map(|_| t("Der Agent beantwortet noch die letzte Frage.")));
    open.frame.set_buttons(&[&send]);
}
