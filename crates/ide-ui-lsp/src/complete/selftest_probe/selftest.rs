use objc2::{DefinedClass, MainThreadOnly};

use crate::LspState;
use crate::editor::{Editor, state_of};
use crate::held::completion::{Answer, Origin};

/// The labels the list shows for `view`, best first; empty when it is closed.
pub fn shown(view: &dyn Editor) -> Vec<String> {
    let Some(list) = crate::complete::open_for(&state_of(view).completion, view) else {
        return vec![];
    };
    let items = list.ivars().items.borrow();
    list.ivars()
        .shown
        .borrow()
        .iter()
        .filter_map(|i| items.get(*i).map(|item| item.label.clone()))
        .collect()
}

/// Selects the first item whose label starts with `label` and accepts it as Return does.
pub fn accept(view: &dyn Editor, label: &str) -> bool {
    let state = state_of(view);
    let Some(list) = crate::complete::open_for(&state.completion, view) else {
        return false;
    };
    let row = {
        let items = list.ivars().items.borrow();
        list.ivars().shown.borrow().iter().position(|i| {
            items
                .get(*i)
                .is_some_and(|item| item.label.trim_start().starts_with(label))
        })
    };
    let Some(row) = row else { return false };
    if let Some(table) = list.ivars().table.borrow().as_ref() {
        table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(row), false);
    }
    crate::complete::command(&state.completion, view, objc2::sel!(insertNewline:))
}

fn completions(labels: &[&str]) -> ide_lsp::Completions {
    let items = labels
        .iter()
        .map(|label| ide_lsp::lsp_types::CompletionItem {
            label: (*label).to_string(),
            ..Default::default()
        })
        .collect();
    ide_lsp::Completions {
        incomplete: false,
        items,
    }
}

/// Opens the list for `view` with items of `labels`, as an answer of its server would.
pub fn show(view: &dyn Editor, labels: &[&str]) {
    crate::complete::list(&state_of(view).completion, view.mtm()).show(
        view,
        Answer::of_server(
            &Origin::Server(crate::selftest_probe::main_slot(view)),
            completions(labels),
        ),
    );
}

/// Opens the list for `view` with items of `labels`, as an answer of its server that knows more of them would.
pub fn show_incomplete(view: &dyn Editor, labels: &[&str]) {
    let mut completions = completions(labels);
    completions.incomplete = true;
    let origin = Origin::Server(crate::selftest_probe::main_slot(view));
    crate::complete::list(&state_of(view).completion, view.mtm()).show(view, Answer::of_server(&origin, completions));
}

/// Opens the list for `view` as the servers of a file answer one request, each with its labels in `answers`.
pub fn answers(view: &dyn Editor, answers: &[&[&str]]) {
    let list = crate::complete::list(&state_of(view).completion, view.mtm());
    let asked = list.ivars().asked.get() + 1;
    list.ivars().asked.set(asked);
    list.wait_at(view, Vec::new());
    for (origin, labels) in (1..).zip(answers) {
        list.show_from(
            view,
            asked,
            Answer::of_server(&Origin::Server(origin), completions(labels)),
        );
    }
}

/// Adds items of `labels` to the list of `view`, as a server that answers after the snippets does.
pub fn join(view: &dyn Editor, labels: &[&str]) {
    let list = crate::complete::list(&state_of(view).completion, view.mtm());
    let answer = Answer::of_server(&Origin::Server(1), completions(labels));
    list.show_from(view, list.ivars().asked.get(), answer);
}

/// Starts filling in a snippet whose tab stops still to visit are `stops`, in UTF-16 code units.
pub fn snippet(view: &dyn Editor, stops: Vec<std::ops::Range<usize>>) {
    let within = 0..view.document().text().len_utf16();
    view.lsp().borrow_mut().snippet = Some(crate::held::completion::Session {
        stops: stops.into_iter().map(|stop| vec![stop]).collect(),
        within,
    });
}

/// The completion panel, for a picture.
pub fn panel(state: &LspState) -> Option<objc2::rc::Retained<objc2_app_kit::NSPanel>> {
    state
        .completion
        .list
        .borrow()
        .as_ref()
        .and_then(|l| l.ivars().panel.borrow().clone())
}
