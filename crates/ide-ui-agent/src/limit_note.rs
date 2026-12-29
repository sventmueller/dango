//! The note above the composer once the plan of the session's account is used up, with the way to hand the thread over
//! to another agent, and the ones that this was done or still waits (E584).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSButton, NSCellImagePosition, NSControlSize, NSImageView, NSStackView, NSTextField};
use splat_i18n::{t, tf};

use crate::{style, ui};
use ide_ui_common::paint;

/// Where the note wraps beside its button at the default text size.
const LABEL_WIDTH: f64 = 560.0;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Note {
    Limit,
    /// The thread went to the agent of that name.
    HandedTo(String),
    /// The agent that takes a thread over does not begin yet, for this reason.
    Awaits(String),
}

pub(crate) struct LimitNote {
    view: Retained<NSStackView>,
    icon: Retained<NSImageView>,
    label: Retained<NSTextField>,
    button: Retained<NSButton>,
}

impl LimitNote {
    /// The note, hidden until there is one to show.
    pub(crate) fn new(mtm: MainThreadMarker, target: &AnyObject) -> LimitNote {
        let text = limit_text();
        let color = paint::text_muted();
        let icon = ui::icon(mtm, LIMIT_SYMBOL, text, style::chat(12.0), &color);
        let label = ui::wrapping(mtm, text, &style::chat_small(), &color, LABEL_WIDTH);
        let title = t("Weitergeben an");
        let button = ui::button(mtm, title, target, sel!(ideAgentHandOver:), 0);
        button.setImage(ide_ui_common::util::symbol("chevron.down", title).as_deref());
        button.setImagePosition(NSCellImagePosition::ImageTrailing);
        ide_ui_common::util::set_label(&button, Some(title));
        ui::hug(&button);
        let row = ui::row(mtm, 6.0, &[&icon, &label, &ui::spacer(mtm), &button]);
        ui::keep_spacing(&row, 6.0);
        row.setHidden(true);
        let note = LimitNote {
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

    pub(crate) fn show(&self, note: Option<&Note>) {
        if let Some(note) = note {
            let (symbol, text) = match note {
                Note::Limit => (LIMIT_SYMBOL, limit_text().to_owned()),
                Note::HandedTo(agent) => ("arrow.right.arrow.left", tf("An {} weitergegeben", &[agent])),
                Note::Awaits(why) => ("hourglass", why.clone()),
            };
            if self.label.stringValue().to_string() != text {
                self.label.setStringValue(&ide_ui_common::util::ns(&text));
                self.icon
                    .setImage(ide_ui_common::util::symbol(symbol, &text).as_deref());
            }
            self.button.setHidden(*note != Note::Limit);
        }
        if self.view.isHidden() == note.is_some() {
            self.view.setHidden(note.is_none());
        }
    }
}

const LIMIT_SYMBOL: &str = "gauge.with.dots.needle.67percent";

fn limit_text() -> &'static str {
    t("Nutzungslimit erreicht. Ein anderer Agent kann im selben Ordner weitermachen.")
}
