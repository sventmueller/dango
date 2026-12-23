//! The search of a terminal view: its find bar, built the first time it opens, and the search under way, whose answer
//! shows only while no other search came after it.

use std::cell::OnceCell;
use std::time::Duration;

use ide_terminal::Found;
use objc2::{DefinedClass, MainThreadOnly};

use super::FindBar;
use crate::pace::Latest;
use crate::pane::Place;
use crate::view::TerminalView;
use ide_ui_common::util::{main_after, main_soon};

/// How long a search runs before the find bar says so, long enough that a quick one only shows its count.
const SEARCH_NOTICE: Duration = Duration::from_millis(250);

#[derive(Default)]
pub(crate) struct Search {
    bar: OnceCell<FindBar>,
    /// Counts the searches begun and ended.
    searches: Latest,
}

impl Search {
    /// Opens the find bar, or puts the keyboard back into it.
    pub(crate) fn open(&self, view: &TerminalView) {
        self.bar(view).open();
    }

    /// Closes the find bar, ends the search and gives the keyboard back to the terminal.
    pub(crate) fn end(&self, view: &TerminalView) {
        self.searches.next();
        if let Some(bar) = self.bar.get() {
            bar.close();
        }
        view.with_session(ide_terminal::Session::end_find);
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
        view.ivars().screen.refresh(view, true);
    }

    /// Opens the find bar with `text` and shows its first match, as typing it would.
    pub(crate) fn search_for(&self, view: &TerminalView, text: &str) {
        let bar = self.bar(view);
        bar.open();
        bar.set_pattern(text);
        self.step(view, None);
    }

    /// Searches for what the find bar holds: `None` anew as its text or options changed, `Some(true)` the next match,
    /// `Some(false)` the previous one. A long history answers later, unless another search came first.
    pub(crate) fn step(&self, view: &TerminalView, step: Option<bool>) {
        let Some(bar) = self.bar.get().filter(|bar| bar.is_open()) else {
            return;
        };
        let (pattern, options) = (bar.pattern(), bar.options());
        let forward = step.unwrap_or(false);
        let (id, asked) = (view.id(), self.searches.next());
        let later = move |found| main_soon(move || answered(id, asked, found));
        let result = view
            .with_session(|session| session.find(&pattern, options, forward, later))
            .unwrap_or_else(|| Err(ide_core::explain::Explained(String::new())));
        match result {
            Ok(None) => main_after(SEARCH_NOTICE, move || still_searching(id, asked)),
            Ok(Some(found)) => {
                self.searches.next();
                bar.show(&Ok(found));
            }
            Err(error) => {
                self.searches.next();
                bar.show(&Err(error));
            }
        }
        view.ivars().screen.refresh(view, true);
    }

    fn bar(&self, view: &TerminalView) -> &FindBar {
        if let Some(bar) = self.bar.get() {
            return bar;
        }
        let bar = FindBar::new(view.mtm(), view.id());
        view.ivars().pane.add(view, bar.view(), Place::Top);
        self.bar.get_or_init(|| bar)
    }

    /// The open find bar, if search `asked` is still the last.
    fn waiting_bar(&self, asked: u64) -> Option<&FindBar> {
        self.bar.get().filter(|bar| bar.is_open() && self.searches.is(asked))
    }
}

/// Shows what search `asked` of view `id` found.
fn answered(id: u64, asked: u64, found: Found) {
    let Some(view) = crate::find(id) else { return };
    let search = &view.ivars().search;
    if let Some(bar) = search.waiting_bar(asked) {
        search.searches.next();
        bar.show(&Ok(found));
        view.ivars().screen.refresh(&view, true);
    }
}

fn still_searching(id: u64, asked: u64) {
    if let Some(view) = crate::find(id)
        && let Some(bar) = view.ivars().search.waiting_bar(asked)
    {
        bar.show_searching();
    }
}
