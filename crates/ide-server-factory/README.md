# ide-server-factory

The Software Factory in Dango's server (docs/phase-22.md, stage 4, E289): the `Factory` the hub hands its clients' factory calls, the `runtime` of `ide_leitstand` that serves them on the main thread, the factory of a server without the Mac's server app (`standalone`), its services where no Mac is there to ask (`host_services`), and the `Host` it reaches the hub through.

```mermaid
flowchart LR
    client["client: factory call"] --> hub["hub"]
    hub --> factory["Factory"]
    factory -->|"main thread"| runtime["runtime of ide_leitstand"]
    runtime -->|"services"| services["host_services, forge"]
    runtime -->|"events through Host"| hub
    iphone["iPhone: order call"] --> order["order_core"] --> runtime
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
