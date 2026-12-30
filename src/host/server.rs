//! The parts of the app that live on this Mac's server as they hear of the connection to it, in the order they need.

use ide_server::Question;
use ide_wire::{Event, capability};

use crate::state::servers::{AtOnce, HearsServer};
use crate::window::AppContext;
use crate::{
    central, companion, leitstand, mac_control, mac_sources, mcp, server_agents, server_tabs, server_workspaces,
};

pub(crate) struct OnServer;

impl HearsServer<AppContext> for OnServer {
    fn at_once(&self, cx: &AppContext) -> AtOnce {
        let back = cx.back();
        Box::new(move |event| leitstand::remote::on_event(&back, event))
    }

    fn heard(&self, cx: &AppContext, event: Option<&Event>) -> bool {
        mcp::errands::heard(cx, event)
            || companion::server::heard(cx, event)
            || server_workspaces::heard(cx, event)
            || server_tabs::heard(cx, event)
            || central::heard(cx, None, event)
            || mac_sources::heard(event)
            || mac_control::heard(event)
    }

    fn taker(&self, addon: &str) -> Option<fn(&AppContext, Question)> {
        match addon {
            capability::WINDOW => Some(server_agents::asked),
            capability::ORDERS => Some(leitstand::remote::asked),
            capability::PHONE => Some(companion::server::asked),
            capability::TOOLS => Some(mcp::errands::asked),
            _ => None,
        }
    }

    fn connected(&self, cx: &AppContext) {
        leitstand::remote::connected(cx);
        companion::server::connected(cx);
        server_workspaces::connected(cx);
        server_agents::connected(cx);
        server_tabs::connected(cx);
        central::connected(cx);
        ide_ui_mac_sources::changed();
        ide_ui_mac_control::changed();
    }

    fn disconnected(&self, cx: &AppContext) {
        leitstand::remote::lost(cx);
        companion::server::disconnected(cx);
        server_workspaces::disconnected(cx);
        server_agents::disconnected(cx);
        central::disconnected(cx);
    }

    fn added_changed(&self, cx: &AppContext, key: &str) {
        central::added_changed(cx, key);
    }

    fn added_heard(&self, cx: &AppContext, key: &str, event: &Event) {
        central::heard(cx, Some(key), Some(event));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_add_ons_the_app_knows_are_carried_out() {
        use ide_wire::capability::{ORDERS, PHONE, TOOLS, WINDOW};
        assert!(
            [ORDERS, PHONE, TOOLS, WINDOW]
                .iter()
                .all(|addon| OnServer.taker(addon).is_some())
        );
        assert!(
            OnServer.taker("holograms").is_none(),
            "a newer server's goes to no handler"
        );
    }
}
