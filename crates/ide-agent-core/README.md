# ide-agent-core

What the four agent sessions (`ide-claude`, `ide-codex`, `ide-opencode`, `ide-acp`) share, so that each holds only its own protocol; it came from Tapa's `term-agent-core` with phase 15 stage 3 (E204) and is shared with Tapa. Dango's `ide-codex` and `ide-opencode` do not use it yet; they follow with the next step of that stage.

- `AgentSession`: the calls a driver of sessions makes on any path, with plain words for what a path cannot do.
- `Core`: the agent's process under the supervisor, the thread behind the state lock, the events, the end of its error output and one end, also after a panic.
- `Event`, `Failure`, `FailureKind`: what a session tells, and what a failure means for the one who started it.
- `Choice`, `PermissionAnswer`, `PlanAnswer`: the user's answers.
- `anthropic`, `diagnostics`: plain types more than one agent reads, the events of the Messages API's stream (the Claude CLI and the own agent `ide-agent`) and the language servers' diagnostics (published by `ide-ui-lsp`, read by `ide-agent`).
- `Writer`, `lines`, `version`, `diff`, `attach`, `reply`: the bounded writer to an agent's input, its output by lines read lossily, `--version`, unified diffs, attachments as text, and waiting for an answer on a thread of its own.

```mermaid
flowchart LR
    claude["ide-claude"] --> core["ide-agent-core: AgentSession, Core, Event"]
    acp["ide-acp"] --> core
    codex["ide-codex, ide-opencode (next step)"] -.-> core
    driver["ide-session, Tapa's term-agents: drivers of sessions"] -->|"AgentSession"| core
    core -->|"spawn, stop, tail"| process["ide-process: Supervisor"]
    core -->|"apply, Change"| thread["ide-thread: Thread"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
