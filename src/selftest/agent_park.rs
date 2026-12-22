//! An AI tab out of view lets go of its cards and builds those in view again when it shows.

use ide_ui_agent::{AgentKey, AgentTab, probe};

use super::agent::tab_of;
use super::{check, helpers};

/// `tab`, hidden behind another tab, lets go of its cards as it does once it stayed out of view.
pub(super) fn lets_go(tab: &AgentTab) {
    let rows = probe::timeline(tab).rows_in_table();
    probe::timeline(tab).park_now();
    let left = probe::timeline(tab).rows_in_table();
    check(
        "an AI tab out of view lets go of its cards",
        rows > 0 && left == 0,
        format!("{rows} rows before, {left} after"),
    );
}

/// The tab `key`, shown again, has its rows and builds the cards in view, then `then` runs. Behind a locked screen a tab
/// rightly waits with its cards, so the check has it build them.
pub(super) fn builds_again(key: AgentKey, then: impl FnOnce() + 'static) {
    let unseen = tab_of(key).is_some_and(|tab| probe::timeline(&tab).show_unseen());
    let seen = move || {
        tab_of(key).map_or((0, 0, 0), |tab| {
            let timeline = probe::timeline(&tab);
            let cards = probe::tab(&tab).inspect().visible.len();
            (timeline.rows_in_table(), timeline.count(), cards)
        })
    };
    let shown = move || matches!(seen(), (rows, count, 1..) if rows == count);
    helpers::wait_until(shown, move |ok| {
        let (rows, count, cards) = seen();
        check(
            "an AI tab shown again builds the cards in view",
            ok,
            format!("{rows} of {count} rows in the table, {cards} cards in view, screen locked: {unseen}"),
        );
        then();
    });
}
