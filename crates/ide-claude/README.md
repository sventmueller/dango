# ide-claude

The Claude connection (E21): the installed `claude` CLI in stream-json mode, one JSON frame per line each way. Frames are read leniently and mapped into the shared thread model (`ide-thread`); control requests in both directions carry permissions, plan approvals, questions, model and mode changes. `xtask/claude-mapping.md` lays down how each frame changes the thread; the partial messages carry the Messages API's stream events, typed in `ide_agent_core::anthropic` for this crate and the own agent (`ide-agent`), and re-exported as `anthropic`. Past sessions are read from the CLI's own transcripts, and a recording can be replayed without a process. Shared with Tapa (phase 15, E204); the session's process, events, end and input queue are `ide-agent-core`'s.

Trust (E22, Tapa's E16): a session whose `Launch::trusted` is false loads only the user's settings and no MCP server (`--setting-sources=user --strict-mcp-config`), so nothing from the project folder configures or runs. A panic on the reader thread ends the session and is reported; a line not in UTF-8 is read with replacement characters. The feature `orders` adds the bounds of a work order's session (`order.rs`, E173, E191), which only Dango's work orders use (G5); `fuzzing` opens the entry points of `fuzz/ide-claude`.

```mermaid
flowchart TB
    app["the app's agent tab or session driver"] -->|"Session::start(Launch): --setting-sources=user --strict-mcp-config unless trusted"| start["ide_agent_core::spawn: Supervisor as Kind::Agent"]
    start --> cli(["claude with stream-json input and output"])
    app -->|"send, answer, interrupt, set_model, ..."| queue[["ide_agent_core::Writer: outgoing lines, bounded"]]
    queue --> writer["thread claude-writer"]
    writer -->|"stdin"| cli
    cli -->|"stdout"| reader["thread claude-reader: lines read lossily, a panic ends the session"]
    cli -->|"stderr"| tail["Core: thread tail, last 64 KiB"]
    reader -->|"protocol::parse per line; stream_event as anthropic::Event"| handle["control frames to Reply, other frames to Mapper"]
    handle -->|"Mapper::map, Thread::apply_all"| thread[("Thread")]
    handle -->|"Core::emit(Event::Changed), on the reader thread"| app
    handle -->|"control_response: the request's Reply, its callback on the reader thread"| reply["Reply: wait or then"]
    timer["ide_core::timer, the app's one timer thread"] -->|"no answer in time: control_cancel_request, then Timeout"| reply
    app -->|"Reply::wait or Reply::then"| reply
    app -->|"history::list, history::rebuild"| transcripts[("the CLI transcripts in its config folder")]
    tests["tests, self-test"] -->|"Replay"| thread
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
