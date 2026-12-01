# ide-codex

OpenAI Codex over its own app-server protocol (E147, "SDK first, ACP as fallback"): `codex app-server` on stdio, a session that fills the shared thread model (`ide-thread`) as an ACP session does, and the management calls Codex offers beyond ACP. An older Codex is refused, so the app takes `codex-acp` through `ide-acp` instead; `docs/codex.md` lays down the framing, the handshake and how each notification changes a thread. Shared with Tapa (phase 15, E204); the session's process, events, end and write queue are `ide-agent-core`'s.

Trust (E22, Tapa's E16): every private app-server start names the workspace's folder in `projects.<folder>.trust_level`, `untrusted` unless `Launch::trusted`, last after every other override, so no `.codex/` configuration, hooks or MCP servers of the project load in an untrusted one. Only a trusted workspace joins Codex's shared daemon through `codex app-server proxy` (E148), as the daemon keeps its own configuration; turning Remote Control on or off changes it for every client. The daemon's status says only `errored` when it has no connection to OpenAI; the session then reads the daemon's last attempt from Codex's own log (`logs_2.sqlite` in Codex's folder, read-only, on a thread of its own), which tells a `409 Conflict` because another app-server of the Mac, such as the ChatGPT app's, holds Remote Control (`remote::Failure::Taken`) apart from every other failure.

Features: `testing` builds the stand-in server (`test_server`) and its program `codex-test-server`, for tests and both apps' self-tests; `orders` adds the bounds of a work order's session (`order.rs`, E173, E191, E193), which only Dango's work orders use (G5); `fuzzing` opens the entry point of `fuzz/ide-codex`.

```mermaid
flowchart TB
    app["the app's agent tab"] -->|"version::probe: codex --version"| probe(["codex --version"])
    app -->|"Session::start(Launch)"| spawn["Supervisor::spawn as Kind::Agent"]
    spawn --> server(["codex app-server, JSON lines over stdio without jsonrpc"])
    server -->|"stderr"| tail["tail of ide-agent-core"]
    writer["thread codex-writer"] -->|"stdin"| server
    server -->|"stdout"| reader["thread codex-reader: lines read lossily, a panic ends the session"]
    opener["thread codex-open"] -->|"initialize, initialized, account/read, thread/start or thread/resume, model/list"| writer
    reader -->|"item/*, turn/*, thread/*: Mapper, Thread::apply_all"| thread[("Thread")]
    reader -->|"requestApproval, requestUserInput, elicitation: asks kept for answer"| thread
    reader -->|"sink(Event)"| app
    app -->|"send, answer, set_mode, set_option"| writer
    app -->|"manage: models, config, MCP, skills, plugins, hooks, goals, review, apps, features, usage"| reply["Reply: then on a thread of its own"]
    reply --> writer
    app -->|"ask_aside: ephemeral thread/fork or thread/start, turn/start, thread/unsubscribe"| reply
    reader -->|"side thread's notifications and requests, before the Mapper"| reply
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
