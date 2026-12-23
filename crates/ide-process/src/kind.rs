//! The kinds of processes the supervisor tells apart.

/// What a process is there for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A shell in a terminal tab.
    Terminal,
    /// A language server.
    LanguageServer,
    /// A coding agent or its adapter.
    Agent,
    /// A web server a project runs while it is developed.
    DevServer,
    Git,
    /// A debug adapter, such as lldb-dap.
    DebugAdapter,
    /// A test run of the Tests panel (E110).
    Test,
    /// Anything else, such as an installer.
    Tool,
    /// A command an agent runs through the app, such as the own agent's shell tool.
    AgentCommand,
    /// A check a work order must pass, such as its `make check`, run by the orchestrator in the gate sandbox (E187).
    Gate,
}
