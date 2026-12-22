# ide-server-common

What the crates of Dango's server (docs/phase-22.md) and its client share: where a connection comes from, the lists clients read by revision, the journal of kept files, the limits and order of the messages on a connection, and the seats of a listener.

```mermaid
flowchart LR
    listener["listener"] -->|"take"| seats["Seats: at most N connections"]
    seats -->|"Seat, given back on drop"| conn["connection"]
    conn -->|"origin"| origin["Origin: local or network"]
    conn -->|"messages"| order["send_order, limits"]
    hub["hub"] -->|"lists by revision"| roster["roster"]
    hub -->|"kept files"| journal[("journal")]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
