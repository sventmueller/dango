//! The self-test's hooks of `health.rs`.

use crate::context::AppContext;

/// Offers `report` as after a run that ended without quitting.
pub(crate) fn offer_health_report(cx: &AppContext, report: String) {
    super::report::offer(cx, report);
}
