//! Asking the sessions for the plan's usage, and the tabs that show an answer.

use std::rc::Rc;
use std::time::SystemTime;

use ide_session::{Handle, UsageWindow};
use ide_ui_common::util::main_soon;
use objc2::MainThreadMarker;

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

/// Takes `report` as the latest answer to `get_usage` of `account`.
pub fn learn_usage(cx: &Rc<crate::State>, account: &str, report: Option<Vec<UsageWindow>>) {
    cx.usage.learn(account, report);
    for tab in cx.tabs() {
        tab.show_usage(cx);
    }
    crate::host::host().account_usage_changed();
}

/// Asks `session`, which runs with Claude account `account`, for the plan's usage when the last answer `cx` keeps of
/// it is old; the answer redraws the status line of every tab.
pub(crate) fn fetch(cx: &Rc<crate::State>, session: &Handle, account: &str, mtm: MainThreadMarker) {
    if !cx.usage.ask(account) {
        return;
    }
    let (account, back) = (account.to_string(), cx.back(mtm));
    session.usage(move |report| {
        main_soon(move || {
            back.with(|cx| learn_usage(cx, &account, report));
        });
    });
}
