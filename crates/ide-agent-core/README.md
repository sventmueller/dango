# ide-agent-core

What the four agent sessions (`ide-claude`, `ide-codex`, `ide-opencode`, `ide-acp`) share, so that each holds only its own protocol (E204). The own agent `ide-agent` has no process and no `Core`; it takes the parts that fit, such as `Prompts` and `anthropic`.

- `AgentSession`: the calls a driver of sessions makes on any path, with plain words for what a path cannot do.
- `Core`: the agent's process under the supervisor, the state with its thread behind one lock, the events, the end of its error output and one end, also after a panic. `change`, `update` and `try_change` change the state and the thread in one step (E517) and tell the listeners once the lock is free; the end always settles the turn and the tool calls that still ran.
- `Turn`: where the session's own turn stands, from the reservation for a message being read to its end.
- `Prompts`, `Acceptance`: what the agent showed of the prompts it was handed.
- `Asks`: the open requests of the agent by id: who takes one for its answer, what withdraws them, and how the thread goes on once none is left.
- `Reply`, `Answering`: the answer to a request of the client, waited for or handed to a callback; a time limit runs on the answering side.
- `Unreadable`: what of a permission request could not be read; such a request never offers a lasting approval and says why (E516).
- `Event`, `Failure`, `FailureKind`: what a session tells, and what a failure means for the one who started it.
- `Choice`, `PermissionAnswer`, `PlanAnswer`: the user's answers.
- `anthropic`, `diagnostics`: plain types more than one agent reads, the events of the Messages API's stream (the Claude CLI and the own agent `ide-agent`) and the language servers' diagnostics (published by `ide-ui-lsp`, read by `ide-agent`).
- `Writer`, `lines`, `version`, `diff`, `attach`: the bounded writer to an agent's input, its output by lines read lossily, `--version`, unified diffs and attachments as text.

```mermaid
flowchart LR
    claude["ide-claude"] --> core["ide-agent-core: AgentSession, Core, Event"]
    acp["ide-acp"] --> core
    codex["ide-codex"] --> core
    opencode["ide-opencode"] --> core
    own["ide-agent"] -->|"single parts"| core
    driver["ide-session: driver of sessions"] -->|"AgentSession"| core
    core -->|"spawn, stop, tail"| process["ide-process: Supervisor"]
    core -->|"apply, Change"| thread["ide-thread: Thread"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
