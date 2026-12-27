//! The app's own tools (docs/phase-40.md) as the agent offers them to the model beside its own. The app asks the user
//! itself where a call needs it; only changes to files go by the agent's policy.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use ide_mcp::catalog::{Group, Tool};
use ide_mcp::client::Client;
use ide_mcp::link::Part;
use ide_thread::Picture;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::chat::{Cancel, ToolSpec};
use crate::policy::{Action, Profile};

/// Where the app that gives the tools listens.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppTools {
    pub folder: PathBuf,
    /// The thread the app knows the agent by.
    pub thread: String,
}

/// What the agent has of its own while it asks the language servers itself.
const OWN: [&str; 6] = [
    "diagnostics",
    "definition",
    "references",
    "code_actions",
    "rename_symbol",
    "apply_code_action",
];

#[derive(Clone)]
pub(crate) struct Connected {
    client: Client,
    pub(crate) given: AppTools,
    /// Kept from the first answer on, so that the prompt cache holds.
    listed: Arc<OnceLock<Vec<&'static Tool>>>,
}

impl Connected {
    pub(crate) fn new(given: AppTools, root: &Path) -> Connected {
        Connected {
            client: Client::new(&given.folder, &given.thread, root),
            given,
            listed: Arc::default(),
        }
    }

    fn listed(&self) -> &[&'static Tool] {
        if let Some(listed) = self.listed.get() {
            return listed;
        }
        match self.client.tools() {
            Ok(tools) => self.listed.get_or_init(|| tools),
            // Asked again later, as a server that starts anew answers in a moment.
            Err(error) => {
                ide_core::diag::report("listing the app's tools", error);
                &[]
            }
        }
    }

    /// The tools for `profile`; those the agent has itself are left out while it `asks_servers`.
    pub(crate) fn specs(&self, profile: Profile, asks_servers: bool) -> Vec<ToolSpec> {
        self.listed()
            .iter()
            .filter(|tool| !(asks_servers && OWN.contains(&tool.name)))
            .filter(|tool| profile == Profile::Write || tool.group != Group::CodeChanges)
            .map(|tool| ToolSpec {
                name: tool.name.to_owned(),
                description: tool.description.to_owned(),
                schema: tool.schema(),
            })
            .collect()
    }

    /// What a call of `name` does, for the policy; `None` for a tool the app does not offer.
    pub(crate) fn action(&self, name: &str, input: &Value) -> Option<Action> {
        let tool = self.listed().iter().find(|tool| tool.name == name)?;
        Some(if tool.group == Group::CodeChanges {
            Action::Write {
                path: input["path"].as_str().unwrap_or(name).to_owned(),
                inside: true,
            }
        } else {
            Action::Internal
        })
    }

    /// The text and pictures a call of `name` gives, and whether it failed.
    pub(crate) fn run(&self, name: &str, input: &Value, cancel: &Cancel) -> (String, Vec<Picture>, bool) {
        let outcome = self.client.call(name, input.clone(), &|| cancel.is_cancelled());
        let (mut text, mut pictures) = (Vec::new(), Vec::new());
        for part in outcome.parts {
            match part {
                Part::Text(more) => text.push(more),
                Part::Picture { base64, .. } => pictures.extend(Picture::decoded(&base64)),
            }
        }
        (text.join("\n"), pictures, outcome.failed)
    }
}
