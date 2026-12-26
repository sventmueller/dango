# ide-server-common

What the crates of Dango's server (docs/phase-22.md) and its client share: where a connection comes from, the connected clients, the lists they read by revision, the calls that run once with the journal of their file, the limits and order of the messages on a connection, and the seats of a listener.

```mermaid
flowchart LR
    listener["listener"] -->|"take"| seats["Seats: at most N connections"]
    seats -->|"Seat, given back on drop"| conn["connection"]
    conn -->|"origin"| origin["Origin: local or network"]
    conn -->|"while connected"| clients["Clients: events and questions to them"]
    conn -->|"messages"| order["send_order, limits"]
    hub["hub"] -->|"lists by revision"| roster["roster"]
    hub -->|"calls under an id"| calls["kept_calls: each once at most"]
    calls -->|"a line for each change"| journal[("journal: file and its log")]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
