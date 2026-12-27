# ide-session

One driver over every agent session (docs/phase-13.md, B37a, E165), with or without a tab: Claude, Codex, OpenCode and ACP agents, and with the feature `own-agent` the app's own agent. `Registry::start` starts a `Launch` under a `SessionId` the app keeps in its context; the `Driver` sends prompts, answers requests by the `RequestRule` it is handed, fans the events out to any number of subscribers and ends every turn with a typed `TurnEnd`. It only coordinates types that own their fields and rules, each in its file under `src/driver/`: `Outgoing` (the queue with its bounds, the gate and what became of each prompt), `Running` (the turn that runs), `Patience` and `Restart` with `Held` (an agent that does not react, its end and its next start with the user's choices), `Requests`, `Checkpoints`, `Agent`, `Life` and `Publisher`. Each session implements `ide_agent_core::AgentSession`, so the driver calls one interface; `Launch::trusted` carries the folder's trust to every path (E22). A view reaches what only some paths offer through this crate's own neutral types, never the session crates themselves: a session's `Handle` (Remote Control, the plan's usage, a background task's output, parking), the overlays' `manage`ment with its `Manage` trait, its action commands and its neutral `model` (status, MCP servers, permissions, hooks, memory, settings, skills, plugins, account, goals, reviews, apps and features of E203), the `agents` a tab can run and `prepare` to start them, `install` for the agents the app installs, a folder's past sessions in `history`, the prompt that hands a conversation over to another agent in `handover` (E584) and the app's `words` for what the agents name only in English. What `manage` needs of the app comes through small interfaces: the `McpStore` that keeps the MCP servers an ACP agent gets, and the `ActionTab` the action commands send prompts and notices through.

Tapa builds this crate from `../dango` (phase 15, E204); what only Dango uses sits behind features that are off by default (G5): `checkpoints` takes the checkpoint before each prompt (I6, E34), `orders` runs a work order's session in its bounds with the order's rule (`order`, E173) and implies `checkpoints`, `own-agent` adds the own agent (E6). The scripted session, the stand-ins and the program `session-stand-in` come with `selftest`.

```mermaid
flowchart TB
    launch["Launch: path, folder, environment, model, resume, choices, trusted; order and git with the features"] -->|"Registry::start"| start["start: the choices, the trust or an order's bounds in the path's terms, or LaunchError"]
    start --> session["one of the sessions behind AgentSession, or the scripted one"]
    session -->|"events on its own threads"| inbox["inbox: control events in order, invalidations coalesced"]
    checkpoint["checkpoint worker (checkpoints)"] -->|"result with the turn id"| inbox
    inbox -->|"Wake: the app's hop to the main thread"| driver["Driver::flush on the main thread"]
    driver -->|"Driver::send, after the checkpoint where one is taken"| session
    driver -->|"each request once"| rule["request rule: the user's, or an order's"]
    rule -->|"allow, deny with a reason"| session
    rule -->|"left to the user: Signal::Waiting"| feeds
    driver -->|"gap in the stream: resync, or NeedsPause"| session
    driver -->|"signals and coalesced changes"| feeds["one feed per subscriber"]
    feeds -->|"Driver::take: Batch, a redraw after a backlog"| views["views: agent tabs, Leitstand, orchestrator"]
    driver -->|"Signal::TurnEnded: succeeded, failed, cancelled, connection lost"| views
    views -->|"Driver::handle, manage::open"| manage["Handle and manage: what only some paths offer, in neutral types"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
