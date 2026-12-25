//! The note above the composer while the agent runs without the project's configuration, with the way to trust the
//! workspace (E21).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSControlSize, NSImageView, NSStackView, NSTextField};
use splat_i18n::t;

use crate::{style, ui};
use ide_ui_common::paint;

/// Where the note wraps beside its button at the default text size.
const LABEL_WIDTH: f64 = 560.0;

/// The note above the composer while the workspace is not trusted.
pub(crate) struct TrustNote {
    view: Retained<NSStackView>,
    icon: Retained<NSImageView>,
    label: Retained<NSTextField>,
    button: Retained<NSButton>,
}

impl TrustNote {
    /// The note, hidden until the tab finds its workspace untrusted.
    pub(crate) fn new(mtm: MainThreadMarker, target: &AnyObject) -> TrustNote {
        let text = t(
            "Arbeitsbereich nicht vertraut: Einstellungen, Skills, Hooks und MCP-Server des Projekts sind nicht geladen.",
        );
        let color = paint::text_muted();
        let icon = ui::icon(mtm, "lock.shield", text, style::chat(12.0), &color);
        let label = ui::wrapping(mtm, text, &style::chat_small(), &color, LABEL_WIDTH);
        let button = ui::button(mtm, t("Arbeitsbereich vertrauen"), target, sel!(ideAgentTrust:), 0);
        ui::hug(&button);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &ui::spacer(mtm), &button]);
        ui::keep_spacing(&row, 6.0);
        row.setHidden(true);
        let note = TrustNote {
            view: row,
            icon,
            label,
            button,
        };
        note.text_size_changed();
        note
    }

    /// Takes the text size the user chose for the agent tabs.
    pub(crate) fn text_size_changed(&self) {
        ui::resize_icon(&self.icon, style::chat(12.0));
        self.label.setFont(Some(&style::chat_small()));
        ui::size_control(&self.button, NSControlSize::Small);
        self.label.setPreferredMaxLayoutWidth(style::chat(LABEL_WIDTH));
    }

    pub(crate) fn view(&self) -> &NSStackView {
        &self.view
    }

    pub(crate) fn show(&self, shown: bool) {
        if self.view.isHidden() == shown {
            self.view.setHidden(!shown);
        }
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn is_shown(&self) -> bool {
        !self.view.isHidden()
    }
}
