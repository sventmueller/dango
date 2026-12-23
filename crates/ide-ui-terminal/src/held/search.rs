//! The search of a terminal view: its find bar, built the first time it opens, and the search under way.

use std::cell::{Cell, OnceCell};
use std::rc::Rc;

use ide_terminal::{FindOptions, Found};
use ide_ui_common::util::ns;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSSearchField, NSTextField, NSView};
use objc2_foundation::NSObject;
use splat_i18n::{t, tf};

use crate::pace::Latest;

#[derive(Default)]
pub(crate) struct Search {
    pub(crate) bar: OnceCell<FindBar>,
    /// Counts the searches begun and ended.
    pub(crate) searches: Latest,
}

impl Search {
    /// The open find bar, if search `asked` is still the last.
    pub(crate) fn waiting_bar(&self, asked: u64) -> Option<&FindBar> {
        self.bar.get().filter(|bar| bar.is_open() && self.searches.is(asked))
    }
}

/// The switches in the field's menu, by the tag of their item.
pub(crate) const CASE: isize = 0;

pub(crate) const REGEX: isize = 1;

pub(crate) const WORD: isize = 2;

/// The switches in the menu of the find bar's field, by the tag of their item.
#[derive(Default)]
pub(crate) struct Switches(pub(crate) [Cell<bool>; 3]);

impl Switches {
    pub(crate) fn options(&self) -> FindOptions {
        let [case, regex, word] = &self.0;
        FindOptions {
            regex: regex.get(),
            case_sensitive: case.get(),
            whole_word: word.get(),
        }
    }
}

/// The bar and its controls.
pub(crate) struct FindBar {
    pub(crate) root: Retained<NSView>,
    pub(crate) field: Retained<NSSearchField>,
    pub(crate) count: Retained<NSTextField>,
    /// Shared with the delegate, whose menu sets them.
    pub(crate) switches: Rc<Switches>,
    /// The field holds its delegate weakly.
    pub(crate) _delegate: Retained<NSObject>,
}

impl FindBar {
    pub(crate) fn view(&self) -> &NSView {
        &self.root
    }

    /// Shows the bar and puts the keyboard into its field, with the field's text selected.
    pub(crate) fn open(&self) {
        self.root.setHidden(false);
        if let Some(window) = self.root.window() {
            window.makeFirstResponder(Some(&self.field));
        }
        // SAFETY: Selecting the field's text with no sender, as the menu command does.
        unsafe { self.field.selectText(None) };
    }

    pub(crate) fn close(&self) {
        self.root.setHidden(true);
        self.count.setStringValue(&ns(""));
    }

    pub(crate) fn is_open(&self) -> bool {
        !self.root.isHidden()
    }

    /// Puts `text` into the field, as typing it would.
    pub(crate) fn set_pattern(&self, text: &str) {
        self.field.setStringValue(&ns(text));
    }

    pub(crate) fn pattern(&self) -> String {
        self.field.stringValue().to_string()
    }

    pub(crate) fn options(&self) -> FindOptions {
        self.switches.options()
    }

    /// Says that the search still runs, in place of the last one's count.
    pub(crate) fn show_searching(&self) {
        self.count.setTextColor(Some(&NSColor::secondaryLabelColor()));
        self.count.setStringValue(&ns(t("Suche läuft …")));
    }

    /// Shows what the search found, or why it could not run.
    pub(crate) fn show(&self, result: &Result<Found, ide_core::explain::Explained>) {
        let text = match result {
            Ok(Found { count: 0, .. }) if self.pattern().is_empty() => String::new(),
            Ok(Found { count: 0, .. }) => t("Keine Treffer").to_string(),
            Ok(Found {
                count,
                current: Some(current),
            }) => tf("{} von {}", &[&(current + 1).to_string(), &count.to_string()]),
            Ok(Found { count, current: None }) => tf("{} Treffer", &[&count.to_string()]),
            Err(_) => t("Ungültiger Ausdruck").to_string(),
        };
        let colour = if result.is_err() {
            NSColor::systemRedColor()
        } else {
            NSColor::secondaryLabelColor()
        };
        self.count.setTextColor(Some(&colour));
        self.count.setStringValue(&ns(&text));
    }
}
