//! The plan's usage, which the status line of Claude's tabs shows: from `get_usage`, which the CLI marks experimental,
//! else from the limits the session reported. The report is the account's, so one answer serves every tab of it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, SystemTime};

use ide_session::{Handle, UsageWindow};
use ide_thread::Thread;

use ide_ui_common::util::main_soon;

/// How old a usage report may get before it is asked for again.
const FRESH: Duration = Duration::from_secs(120);

/// An answer to `get_usage` with when it came; none where the session could not say.
type Report = (SystemTime, Option<Vec<UsageWindow>>);

/// The latest answer to `get_usage` of each Claude account with when it came, and the accounts a question is out for.
#[derive(Default)]
pub(crate) struct Usage {
    report: RefCell<HashMap<String, Report>>,
    asking: RefCell<HashSet<String>>,
}

/// A window of the plan.
pub struct Window {
    /// The CLI's name for it, `five_hour` or `seven_day`.
    pub name: String,
    /// The share used, from 0 to 1.
    pub used: f64,
    /// When it starts over, as the status line writes it.
    pub resets: Option<String>,
}

/// The plan's weekly and five-hour window, in that order and where known: from the latest report `cx` keeps of
/// `account`, else from what `thread`'s session reported.
pub(crate) fn windows(cx: &crate::State, thread: &Thread, account: &str) -> Vec<Window> {
    let report = cx.usage.report.borrow().get(account).and_then(|(_, r)| r.clone());
    windows_of(thread, report)
}

/// The plan's five-hour and weekly window of Claude account `account`, in that order, as its latest report has them,
/// with when it came.
pub fn account_usage(cx: &crate::State, account: &str) -> Option<(SystemTime, Vec<Window>)> {
    let report = cx.usage.report.borrow();
    let (at, windows) = report.get(account)?;
    let mut windows: Vec<Window> = windows
        .iter()
        .flatten()
        .filter(|w| matches!(w.name.as_str(), "seven_day" | "five_hour"))
        .map(|w| Window {
            name: w.name.clone(),
            used: w.utilization.unwrap_or(0.0) / 100.0,
            resets: w.resets_at.as_deref().map(super::iso_time),
        })
        .collect();
    windows.sort_by_key(|w| w.name != "five_hour");
    Some((*at, windows))
}

/// Whether to ask for the usage of `account` outside a tab: its latest report is old and no question is out, which
/// asking makes one until `learn_usage` takes the answer.
pub fn ask_usage(cx: &crate::State, account: &str) -> bool {
    let stale = cx
        .usage
        .report
        .borrow()
        .get(account)
        .is_none_or(|(at, _)| at.elapsed().unwrap_or(FRESH) >= FRESH);
    stale && cx.usage.asking.borrow_mut().insert(account.to_string())
}

/// Takes `report` as the latest answer to `get_usage` of `account` on the main thread soon, for an answer that came
/// on another thread.
pub fn learn_usage_soon(account: String, report: Option<Vec<UsageWindow>>) {
    main_soon(move || learn_usage(&crate::host::state(), &account, report));
}

/// Takes `report` as the latest answer to `get_usage` of `account`.
pub fn learn_usage(cx: &crate::State, account: &str, report: Option<Vec<UsageWindow>>) {
    cx.usage.asking.borrow_mut().remove(account);
    cx.usage
        .report
        .borrow_mut()
        .insert(account.to_string(), (SystemTime::now(), report));
    let tabs = cx.agent_tabs.tabs.borrow().clone();
    for tab in tabs {
        tab.refresh_in(cx);
    }
    crate::host::host().account_usage_changed();
}

/// `windows` with `report` as the latest answer to `get_usage`.
fn windows_of(thread: &Thread, report: Option<Vec<UsageWindow>>) -> Vec<Window> {
    let report = report.filter(|_| thread.agent() == ide_session::agents::CLAUDE);
    let mut windows: Vec<Window> = match report.filter(|r| !r.is_empty()) {
        Some(report) => report
            .iter()
            .map(|w| Window {
                name: w.name.clone(),
                used: w.utilization.unwrap_or(0.0) / 100.0,
                resets: w.resets_at.as_deref().map(super::iso_time),
            })
            .collect(),
        None => thread
            .rate_limits()
            .iter()
            .map(|l| Window {
                name: l.window.clone(),
                used: l.utilization.unwrap_or(0.0),
                resets: l.resets_at.map(super::time_of_day),
            })
            .collect(),
    };
    windows.retain(|w| matches!(w.name.as_str(), "seven_day" | "five_hour"));
    windows.sort_by_key(|w| w.name != "seven_day");
    windows
}

/// Asks `session`, which runs with Claude account `account`, for the plan's usage when the last answer `cx` keeps of
/// it is old; the answer redraws the status line of every tab.
pub(crate) fn fetch(cx: &crate::State, session: &Handle, account: &str) {
    let usage = &cx.usage;
    let stale = usage
        .report
        .borrow()
        .get(account)
        .is_none_or(|(at, _)| at.elapsed().unwrap_or(FRESH) >= FRESH);
    if !stale || !usage.asking.borrow_mut().insert(account.to_string()) {
        return;
    }
    let account = account.to_string();
    session.usage(move |report| {
        learn_usage_soon(account, report);
    });
}

#[cfg(test)]
mod tests {
    use ide_thread::{LimitStatus, RateLimit, ThreadId, Update};

    use super::*;

    #[test]
    fn a_claude_account_report_cannot_override_an_acp_threads_limits() {
        let report = vec![UsageWindow {
            name: "five_hour".into(),
            utilization: Some(80.0),
            ..Default::default()
        }];
        let mut acp = Thread::new(ThreadId::from("acp"), "codex-acp", "/work");
        acp.apply(Update::RateLimit(RateLimit {
            window: "five_hour".into(),
            status: LimitStatus::Allowed,
            utilization: Some(0.2),
            resets_at: None,
        }));
        assert_eq!(windows_of(&acp, Some(report.clone()))[0].used, 0.2);
        let claude = Thread::new(ThreadId::from("claude"), ide_session::agents::CLAUDE, "/work");
        assert_eq!(windows_of(&claude, Some(report))[0].used, 0.8);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;
