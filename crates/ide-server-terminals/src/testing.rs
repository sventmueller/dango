//! A server of terminals alone, for the tests of the crates above this one too.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::path::Path;
use std::sync::{Arc, Weak};

use ide_server_common::clients::Clients;
use ide_server_tabs::Tabs;
use ide_thread::actor::{self, Actor};
use ide_wire::{TerminalProgram, TerminalSpec};

use crate::{Host, Terminals};

/// Tabs, clients and terminals without the rest of a server.
pub struct Server {
    tabs: Tabs,
    connected: Clients,
    terminals: Terminals,
}

impl Server {
    pub fn new() -> Arc<Server> {
        Arc::new_cyclic(|me: &Weak<Server>| Server {
            tabs: Tabs::default(),
            connected: Clients::default(),
            terminals: Terminals::new(me.clone()),
        })
    }

    pub fn terminals(&self) -> &Terminals {
        &self.terminals
    }
}

impl Host for Server {
    fn terminals(&self) -> &Terminals {
        &self.terminals
    }

    fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    fn connected(&self) -> &Clients {
        &self.connected
    }
}

/// Opens a terminal in `dir` that runs `script` in `sh`; its number.
pub fn open_terminal(terminals: &Terminals, dir: &Path, script: &str) -> u64 {
    let spec = TerminalSpec {
        program: TerminalProgram::Command {
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script.into()],
        },
        cwd: dir.to_path_buf(),
        columns: 80,
        rows: 24,
        env: vec![("PATH".into(), "/usr/bin:/bin".into())],
        shell_integration: false,
        ssh_integration: false,
        scrollback: 1000,
        name: Some("probe".into()),
    };
    let opened = terminals.open(spec, &Actor::of(actor::LOCAL));
    opened.expect("the terminal opens").id
}
