//! The note above the composer while the agent runs without the project's configuration, with the way to trust the
//! workspace (E21).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::NSStackView;
use splat_i18n::t;

use crate::{style, ui};
use ide_ui_common::paint;

/// The note above the composer while the workspace is not trusted.
pub(crate) struct TrustNote {
    view: Retained<NSStackView>,
}

impl TrustNote {
    /// The note, hidden until the tab finds its workspace untrusted.
    pub(crate) fn new(mtm: MainThreadMarker, target: &AnyObject) -> TrustNote {
        let text = t(
            "Arbeitsbereich nicht vertraut: Einstellungen, Skills, Hooks und MCP-Server des Projekts sind nicht geladen.",
        );
        let color = paint::text_muted();
        let icon = ui::icon(mtm, "lock.shield", text, 12.0, &color);
        let label = ui::wrapping(mtm, text, &style::chat_small(), &color, 560.0);
        let button = ui::button(mtm, t("Arbeitsbereich vertrauen"), target, sel!(ideAgentTrust:), 0);
        ui::hug(&button);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &ui::spacer(mtm), &button]);
        row.setHidden(true);
        TrustNote { view: row }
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
