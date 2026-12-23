//! The views of the Git panel as its parts reach them: branch and remote controls, progress, problems, the commit
//! message and the list; `views` builds them.

use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSBox, NSButton, NSControlStateValueOn, NSOutlineView, NSPopUpButton, NSProgressIndicator,
    NSStackView, NSTextField, NSTextView, NSView,
};
use splat_i18n::t;

use super::text::Problem;
use ide_ui_common::ui_size;
use ide_ui_common::util::ns;

/// How far the panel's content keeps from the sidebar's edges: as far as the panel's title.
pub(super) const MARGIN: f64 = 8.0;
/// The room beside the text of a problem: its symbol, the button that closes it and the spacing around them.
pub(crate) const PROBLEM_INSET: f64 = 52.0;
/// The room the conflict banner keeps around its text.
pub(crate) const BANNER_INSET: f64 = 16.0;

pub(crate) struct Ui {
    pub(crate) page: Retained<NSView>,
    /// The ahead/behind count with fetch, pull and push, at the end of the panel's title row.
    pub(crate) header: Retained<NSStackView>,
    pub(crate) empty: Retained<NSView>,
    pub(crate) content: Retained<NSStackView>,
    pub(crate) branch: Retained<NSPopUpButton>,
    pub(crate) distance: Retained<NSTextField>,
    pub(crate) fetch: Retained<NSButton>,
    pub(crate) pull: Retained<NSButton>,
    pub(crate) push: Retained<NSButton>,
    pub(crate) progress_row: Retained<NSStackView>,
    pub(crate) progress: Retained<NSProgressIndicator>,
    pub(crate) progress_label: Retained<NSTextField>,
    pub(crate) cancel: Retained<NSButton>,
    pub(crate) banner: Banner,
    /// The note that git runs neutralised, while the user does not trust the workspace.
    pub(crate) untrusted: Retained<NSView>,
    pub(crate) problem_row: Retained<NSStackView>,
    pub(crate) problem_label: Retained<NSTextField>,
    pub(crate) problem_output: Retained<NSButton>,
    pub(crate) message: Retained<NSTextView>,
    pub(crate) placeholder: Retained<NSTextField>,
    /// Asks a model for the commit message (E88).
    #[cfg(feature = "messages")]
    pub(crate) ai: Retained<NSButton>,
    #[cfg(feature = "messages")]
    pub(crate) ai_box: super::ai_box::AiBox,
    pub(crate) amend: Retained<NSButton>,
    pub(crate) commit: Retained<NSButton>,
    pub(crate) outline: Retained<NSOutlineView>,
}

/// The note that a merge or rebase stopped at conflicts, with what carries it on or abandons it.
pub(crate) struct Banner {
    pub(crate) view: Retained<NSBox>,
    pub(crate) title: Retained<NSTextField>,
    pub(crate) detail: Retained<NSTextField>,
    pub(crate) resume: Retained<NSButton>,
    pub(crate) abort: Retained<NSButton>,
}

impl Ui {
    /// The width a wrapping text in a row of the panel has, inside the margins and the space of `inset`.
    pub(crate) fn text_width(&self, inset: f64) -> f64 {
        text_width(&self.page, inset)
    }

    /// Shows `problem` above the commit message, or hides the row.
    pub(crate) fn show_problem(&self, problem: Option<&Problem>) {
        let Some(problem) = problem else {
            self.problem_row.setHidden(true);
            return;
        };
        self.problem_label
            .setPreferredMaxLayoutWidth(self.text_width(PROBLEM_INSET));
        self.problem_label.setStringValue(&ns(&problem.message));
        self.problem_output.setHidden(problem.output.is_none());
        self.problem_output.setTitle(&ns(if problem.hook {
            t("Ausgabe des Hooks …")
        } else {
            t("Details …")
        }));
        self.problem_row.setHidden(false);
    }

    /// The commit message as it stands in its field.
    pub(crate) fn message_text(&self) -> String {
        self.message.string().to_string()
    }

    /// The placeholder shows while the message is empty and says what an empty message does when amending.
    pub(crate) fn show_placeholder(&self) {
        let amend = self.amend.state() == NSControlStateValueOn;
        let text = if amend {
            t("Nachricht (leer: bisherige behalten)")
        } else {
            t("Nachricht (⌘↩ zum Committen)")
        };
        self.placeholder.setStringValue(&ns(text));
        self.placeholder.setHidden(!self.message_text().is_empty());
        self.message.setAccessibilityPlaceholderValue(Some(&ns(text)));
    }
}

/// The width a wrapping text in a row of `page` has, inside the margins and the space `inset` takes at the interface
/// size.
pub(crate) fn text_width(page: &NSView, inset: f64) -> f64 {
    (page.frame().size.width - 2.0 * MARGIN - ui_size::scaled(inset)).max(120.0)
}
