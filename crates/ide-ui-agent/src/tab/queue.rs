//! The rows above the composer: a compaction that runs, and the messages that wait for the turn to end, each with a
//! button that drops it.

use ide_thread::UserMessage;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSStackView, NSView};
use splat_i18n::{t, tf};

use crate::{format, style, ui};
use ide_ui_common::paint;

pub(crate) struct QueueRows {
    view: Retained<NSStackView>,
}

/// The place in `queue` and the text of each message that has a row: one that waits for the session to start shows in
/// the timeline instead.
pub(crate) fn listed(queue: &[UserMessage]) -> Vec<(usize, String)> {
    (queue.iter().enumerate())
        .filter(|(_, message)| message.waiting_key().is_none())
        .map(|(place, message)| (place, message.text.clone()))
        .collect()
}

impl QueueRows {
    pub(crate) fn new(mtm: MainThreadMarker) -> QueueRows {
        let view = ui::column(mtm, 4.0, &[]);
        ui::keep_spacing(&view, 4.0);
        QueueRows { view }
    }

    pub(crate) fn view(&self) -> &NSStackView {
        &self.view
    }

    /// Shows a row for each message of `queue`, below one for the compaction while the agent is `compacting`; the
    /// buttons tell `target` the message's place.
    pub(crate) fn show(&self, target: &AnyObject, compacting: bool, queue: &[(usize, String)]) {
        for view in self.view.arrangedSubviews().iter() {
            self.view.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let mtm = self.view.mtm();
        if compacting {
            ui::add_full_width(&self.view, &compaction(mtm));
        }
        for (place, text) in queue {
            ui::add_full_width(&self.view, &waiting(mtm, target, *place, text));
        }
        self.view.setHidden(queue.is_empty() && !compacting);
    }
}

fn compaction(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let spinner = ui::spinner(mtm);
    let label = ui::label(
        mtm,
        t("Verdichtet den Kontext …"),
        &style::chat_small(),
        &paint::text_muted(),
    );
    ui::row(mtm, 6.0, &[&spinner as &NSView, &label, &ui::spacer(mtm)])
}

/// The row of the message `text` at `place` of the queue.
fn waiting(mtm: MainThreadMarker, target: &AnyObject, place: usize, text: &str) -> Retained<NSStackView> {
    let color = paint::text_muted();
    let icon = ui::icon(mtm, "clock", t("Wartet"), style::chat(11.0), &color);
    let label = ui::label(
        mtm,
        &tf("Wartet: {}", &[&format::first_line(text, 120)]),
        &style::chat_small(),
        &color,
    );
    let remove = ui::symbol_button(
        mtm,
        "xmark.circle.fill",
        t("Aus der Warteschlange nehmen"),
        style::chat(11.0),
        target,
        sel!(ideAgentRemoveQueued:),
        isize::try_from(place).unwrap_or(-1),
    );
    ui::row(mtm, 6.0, &[&icon as &NSView, &label, &ui::spacer(mtm), &remove])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_keeps_the_place_in_the_queue_past_messages_the_timeline_shows() {
        let message = |text: &str, id: Option<String>| UserMessage {
            text: text.into(),
            message_id: id,
            ..UserMessage::default()
        };
        let starts = Some(format!("{}1", ide_thread::WAITING_ID));
        let queue = [message("first", starts), message("second", None)];
        assert_eq!(listed(&queue), [(1, "second".to_string())]);
    }
}
