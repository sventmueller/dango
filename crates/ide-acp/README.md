# ide-acp

Agents over the Agent Client Protocol (E4, E5, E19), such as Codex, Antigravity (`agy acp`) or Gemini CLI: a session that fills the shared thread model (`ide-thread`) and its `Capabilities` from the protocol, the register of agents the app knows, and installing them with pinned versions. Shared with Tapa (phase 15, E204); the session's process, events, end and input queue are `ide-agent-core`'s. The protocol runs through the `agent-client-protocol` crate, whose types stay inside this one; `docs/acp.md` lays down how each update changes a thread.

An agent runs from its own command on the login shell's PATH, found outside the workspace (`ide_process::tool::which_outside`), else from the version the app installed into `<data folder>/agents/<id>/<version>/`, never from a program inside the workspace. Installing happens only on the user's word: a preset's pinned version (an npm package checked against its `integrity`, or an archive per Mac checked against its SHA-256), or the exact version a registry entry names (its archive's SHA-256 where the entry gives one, else only after the user confirmed; npm and uv packages are checked by their tools; an unversioned package is refused). npm installs with `--ignore-scripts` first and runs the package's scripts only once the lock file names the expected version and integrity. Each agent keeps its previous version for going back. The ACP registry is fetched only when the user asks; the network is `ide_net` behind the `Net` trait, so the tests stand in for it.

Trust (E22, Tapa's E16): `Launch::trusted` says whether the workspace is trusted. In one that is not, no MCP server is handed over, OpenCode starts with the variables that skip the project's configuration, and every other agent, including one from the registry, is refused with `SessionError::Untrusted`, since none of them has a switch for it. A panic on the connection's thread ends the session and is reported; a line not in UTF-8 is read with replacement characters. The feature `fuzzing` opens the entry points of `fuzz/ide-acp`, `testing` the scripted test agent and the recorder.

```mermaid
flowchart TB
    app["the app's agent tab or session driver"] -->|"Session::start(Launch), refused when untrusted and without a switch"| spawn["ide_agent_core::spawn: Supervisor as Kind::Agent"]
    spawn --> agent(["agent process, JSON-RPC over stdio"])
    agent -->|"stderr"| tail["Core: thread tail"]
    app -->|"Session::start"| conn["thread acp-AGENT: the connection under block_on, a panic ends the session"]
    conn <-->|"stdin, stdout"| agent
    conn -->|"initialize, then session/new or session/load with the MCP servers of a trusted workspace"| agent
    conn -->|"session/update: Mapper, Core::apply"| thread[("Thread")]
    conn -->|"session/request_permission: asks kept for answer"| thread
    conn -->|"Core::emit(Event), on the connection thread"| app
    app -->|"AgentSession: submit, cancel, stop, set_mode, set_option, ..."| request["a task of the connection per request with a deadline from the timer of ide-core"]
    request --> conn
    app -->|"register::available, Launch::of_preset"| path["ide_process::tool::which_outside: the login shell's PATH, outside the workspace"]
    path -->|"not there"| installs["Installs: the version the app installed, data folder/agents"]
    app -->|"Register::cached, Register::fetch"| net["ide_net: Net, HTTPS"]
    net --> registry[("ACP registry")]
    settings["the settings' Install, Update, Back"] -->|"Installer::install on the user's word: download with checksum, npm, uv"| net
    net --> installs
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
