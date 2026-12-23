//! Asking the sessions for the plan's usage, and the tabs that show an answer.

use std::time::SystemTime;

use ide_session::{Handle, UsageWindow};
use ide_ui_common::util::main_soon;

use crate::usage::Window;

/// The plan's five-hour and weekly window of Claude account `account`, in that order, as its latest report has them,
/// with when it came.
pub fn account_usage(cx: &crate::State, account: &str) -> Option<(SystemTime, Vec<Window>)> {
    cx.usage.of_account(account)
}

/// Whether to ask for the usage of `account` outside a tab: its latest report is old and no question is out, which
/// asking makes one until `learn_usage` takes the answer.
pub fn ask_usage(cx: &crate::State, account: &str) -> bool {
    cx.usage.ask(account)
}

/// Takes `report` as the latest answer to `get_usage` of `account` on the main thread soon, for an answer that came
/// on another thread.
pub fn learn_usage_soon(account: String, report: Option<Vec<UsageWindow>>) {
    main_soon(move || learn_usage(&crate::host::state(), &account, report));
}

/// Takes `report` as the latest answer to `get_usage` of `account`.
pub fn learn_usage(cx: &crate::State, account: &str, report: Option<Vec<UsageWindow>>) {
    cx.usage.learn(account, report);
    for tab in cx.tabs() {
        tab.refresh_in(cx);
    }
    crate::host::host().account_usage_changed();
}

/// Asks `session`, which runs with Claude account `account`, for the plan's usage when the last answer `cx` keeps of
/// it is old; the answer redraws the status line of every tab.
pub(crate) fn fetch(cx: &crate::State, session: &Handle, account: &str) {
    if !cx.usage.ask(account) {
        return;
    }
    let account = account.to_string();
    session.usage(move |report| {
        learn_usage_soon(account, report);
    });
}
