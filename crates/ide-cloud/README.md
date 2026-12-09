# ide-cloud

The private CloudKit database of one container, as both the Mac app and the iPhone companion use it: the account's state, saving and fetching records by name in the default zone, every record of a type, a query subscription that pushes on new and changed records of a type, and the record a push is about. The caller names the container; completion handlers run on CloudKit's queues.

```mermaid
flowchart LR
    app["Mac app / ide-companion-ios"] -->|"Cloud::new(container)"| cloud["Cloud: private database"]
    cloud -->|"account()"| status["Account"]
    cloud -->|"save(kind, name, fields)"| db[("CloudKit private database")]
    cloud -->|"fetch(name, keys)"| db
    cloud -->|"query(kind, keys)"| db
    cloud -->|"subscribe(id, kind)"| db
    db -->|"push on new or changed record"| push["record_of_push(userInfo)"]
    push --> app
```

The API is documented in [`src/lib.rs`](src/lib.rs).
