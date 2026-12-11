//! A compaction in an AI tab: the tab counts as working and a running line shows above the composer (E286).

use std::path::PathBuf;

use ide_ui_agent::AgentKey;

use super::agent::{self, NAME, controller_of, picture, tab_of, when_drawn};
use super::{check, give_up};

const STATUS: &str = r#"{"type":"system","subtype":"status","status":"compacting","session_id":"s","uuid":"u"}"#;
const STATUS_DONE: &str = r#"{"type":"system","subtype":"status","status":null,"session_id":"s","uuid":"u"}"#;

/// A compaction shows as a running line above the composer and the tab as working (E286).
pub(super) fn run(root: PathBuf, key: AgentKey, first: AgentKey) {
    let Some(tab) = tab_of(key) else {
        return give_up(NAME, "the AI tab is open");
    };
    tab.probe().feed(STATUS);
    let compacting = tab.snapshot().activity() == Some(ide_thread::Activity::Compacting);
    check(
        "a compaction counts as work",
        compacting && tab.snapshot().busy(),
        format!("{:?}", tab.snapshot().activity()),
    );
    when_drawn(root, move |root| {
        if let Some(controller) = controller_of(&root) {
            picture(&controller, "agent-compacting");
        }
        if let Some(tab) = tab_of(key) {
            tab.probe().feed(STATUS_DONE);
        }
        super::agent_plan::run(root, key, first, agent::context);
    });
}
