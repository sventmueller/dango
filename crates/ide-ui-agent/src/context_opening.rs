//! Opens the breakdown of an agent tab's context window, which has the CLI count every row exactly.

use objc2_app_kit::NSView;

use crate::context_view;
use crate::tab::AgentTab;

/// Opens the breakdown of `tab` at `anchor`.
pub(crate) fn show(tab: &AgentTab, anchor: &NSView) {
    let Some(state) = tab.agents() else { return };
    let thread = tab.snapshot();
    let Some(breakdown) = &thread.usage().breakdown else {
        return;
    };
    context_view::show(&state.context_gauges, tab.key, breakdown, anchor);
    if !breakdown.exact
        && let Some(session) = tab.session()
    {
        session.refresh_context();
    }
}
