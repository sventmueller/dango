# ide-ui-agent-model

What an agent tab holds and decides without AppKit (E98, E99): its state with the queue, the picks and the outbox, the session it drives in a registry and the source of its thread, how a prompt flows to the session and back, which parts of the tab a change of the thread touches, the work of its session, the output of a background task, and behind the feature `headless` a tab without its window for tests. The crate reaches the app through its `Host`, which the agent tabs install.

```mermaid
flowchart LR
    tab["agent tab"] -->|"prompt"| flow["flow: queue, outbox"]
    flow -->|"send"| driven["driven: session in a registry"]
    driven -->|"Change of the thread"| refresh["refresh: parts touched"]
    refresh --> tab
    driven --> work["work, task_output"]
    headless["headless tab"] -->|"tests"| flow
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
