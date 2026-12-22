//! A compaction in an AI tab: the tab counts as working and a running line shows above the composer (E286).

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{self, NAME, controller_of, picture, tab_of, when_drawn};
use super::give_up;

const STATUS: &str = r#"{"type":"system","subtype":"status","status":"compacting","session_id":"s","uuid":"u"}"#;
const STATUS_DONE: &str = r#"{"type":"system","subtype":"status","status":null,"session_id":"s","uuid":"u"}"#;

/// A compaction shows as a running line above the composer (E286).
pub(super) fn run(root: PathBuf, key: AgentKey, first: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    ide_ui_agent::probe::tab(&tab).feed(STATUS);
    when_drawn(root, move |root| {
        if let Some(controller) = controller_of(&root) {
            picture(&controller, "agent-compacting");
        }
        if let Some(tab) = tab_of(key) {
            ide_ui_agent::probe::tab(&tab).feed(STATUS_DONE);
        }
        super::agent_plan::run(root, key, first, agent::context);
    });
}
