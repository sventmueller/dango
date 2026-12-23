//! The overlays' management of an ACP agent another process runs, such as the server (E291): the MCP servers it gets
//! are the app's, which the app's own store manages here, and what needs the session crosses to that process.

use super::model::{Account, Aside, Exported, McpCaps, McpDraft, McpServer, Memory, Scope, Settings, StatusSection};
use super::{Done, Manage};

pub(super) struct AcpThere {
    /// The app's part, without the session.
    pub(super) here: super::acp::Acp,
    /// The part of the process that runs the session.
    pub(super) there: Box<dyn Manage>,
}

impl Manage for AcpThere {
    fn live(&self) -> bool {
        self.there.live()
    }

    fn status(&self, done: Done<Vec<StatusSection>>) {
        self.here.status(done);
    }

    fn export(&self, done: Done<Exported>) {
        self.here.export(done);
    }

    fn mcp_caps(&self) -> McpCaps {
        self.here.mcp_caps()
    }

    fn mcp_servers(&self, done: Done<Vec<McpServer>>) {
        self.here.mcp_servers(done);
    }

    fn mcp_toggle(&self, name: &str, enabled: bool, done: Done<()>) {
        self.here.mcp_toggle(name, enabled, done);
    }

    fn mcp_add(&self, draft: McpDraft, done: Done<()>) {
        self.here.mcp_add(draft, done);
    }

    fn mcp_remove(&self, name: &str, scope: Scope, done: Done<()>) {
        self.here.mcp_remove(name, scope, done);
    }

    fn memory(&self, done: Done<Memory>) {
        self.here.memory(done);
    }

    fn settings(&self, done: Done<Settings>) {
        self.here.settings(done);
    }

    fn set_setting(&self, key: &str, value: &str, done: Done<()>) {
        self.there.set_setting(key, value, done);
    }

    fn aside(&self, question: &str, before: &[Aside], done: Done<Aside>) {
        self.there.aside(question, before, done);
    }

    fn account(&self, done: Done<Account>) {
        self.there.account(done);
    }

    fn sign_out(&self, done: Done<()>) {
        self.there.sign_out(done);
    }
}
