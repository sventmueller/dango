//! The bar after a turn, „N Dateien geändert · Prüfen“ (E356), with what it keeps of the turn's review and the sheet
//! that shows it. Reading the review and taking parts back is `checkpoint::review`'s.

mod sheet;

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Weak;

use ide_agent_host::turn_review::TurnReview;
use ide_git::CommitId;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSImageView, NSStackView, NSTextField, NSView};
use splat_i18n::{t, tf};

use crate::{style, ui};
use ide_ui_common::paint;

pub(crate) use sheet::{Sheet, Target};

/// The tab whose last turn is reviewed, as the controls of the bar and the sheet reach it.
pub(crate) trait TurnReviewed {
    fn open_review(&self);
    /// Takes back the parts the user unticked.
    fn reject_parts(&self);
    /// Brings back what the latest rejection took.
    fn undo_rejection(&self);
    fn close_review(&self);
}

/// The review of the last turn as the tab shows it.
pub(crate) struct Shown {
    /// The folder the turn's paths are relative to.
    pub(crate) root: PathBuf,
    pub(crate) review: TurnReview,
    /// The files the user marked as looked through.
    pub(crate) viewed: BTreeSet<PathBuf>,
}

/// The bar above the composer after a turn that changed files, and the review it opens.
pub(crate) struct TurnBar {
    pub(crate) view: Retained<NSStackView>,
    icon: Retained<NSImageView>,
    pub(crate) label: Retained<NSTextField>,
    separator: Retained<NSTextField>,
    check: Retained<NSButton>,
    pub(crate) target: Retained<Target>,
    pub(crate) shown: RefCell<Option<Shown>>,
    /// The checkpoint whose review is being read, so that an answer for an older turn is dropped.
    pub(crate) awaited: RefCell<Option<CommitId>>,
    pub(crate) sheet: RefCell<Option<Sheet>>,
    /// Whether taking back or its undo runs, during which neither starts again.
    pub(crate) busy: Cell<bool>,
}

impl TurnBar {
    /// The bar, hidden until a turn changed files.
    pub(crate) fn new(mtm: MainThreadMarker) -> TurnBar {
        let target = Target::new(mtm);
        let color = paint::text_muted();
        let icon = ui::icon(
            mtm,
            "doc.badge.ellipsis",
            t("Geänderte Dateien"),
            style::chat(12.0),
            &color,
        );
        let label = ui::label(mtm, "", &style::chat_small(), &color);
        let separator = ui::label(mtm, "·", &style::chat_small(), &color);
        let check = ui::link(mtm, t("Prüfen"), &target, sel!(ideTurnReviewOpen:), 0);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &separator, &check, &ui::spacer(mtm)]);
        ui::keep_spacing(&row, 6.0);
        row.setHidden(true);
        TurnBar {
            view: row,
            icon,
            label,
            separator,
            check,
            target,
            shown: RefCell::new(None),
            awaited: RefCell::new(None),
            sheet: RefCell::new(None),
            busy: Cell::new(false),
        }
    }

    pub(crate) fn view(&self) -> &NSView {
        &self.view
    }

    /// Takes the text size the user chose for the agent tabs.
    pub(crate) fn text_size_changed(&self) {
        ui::resize_icon(&self.icon, style::chat(12.0));
        self.label.setFont(Some(&style::chat_small()));
        self.separator.setFont(Some(&style::chat_small()));
        self.check.setFont(Some(&style::chat_small()));
    }

    /// Lets the bar's controls reach `tab`, once it is shared.
    pub(crate) fn attach(&self, tab: Weak<dyn TurnReviewed>) {
        self.target.attach(tab);
    }

    pub(crate) fn show(&self, files: usize) {
        let text = if files == 1 {
            t("Eine Datei geändert").to_string()
        } else {
            tf("{} Dateien geändert", &[&files.to_string()])
        };
        self.label.setStringValue(&ide_ui_common::util::ns(&text));
        self.view.setHidden(files == 0);
    }
}
