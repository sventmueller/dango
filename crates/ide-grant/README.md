# ide-grant

How the Mac hands the iPhones the servers it is connected to (docs/phase-32.md, E466): which iPhones the user let in, what each lacks at a server, the records in iCloud that hand a server on, and the trust in a remote workspace its server is told of. The app asks about a new iPhone, reaches iCloud and the servers, and keeps what a look came to.

```mermaid
flowchart TB
    app["app: iPhones, servers, iCloud"] --> look["look"]
    look -->|"new iPhone?"| phones["phones: asked, let in, refused"]
    look -->|"what is missing"| plan["plan: records to save and remove"]
    plan --> look
    look -->|"Outcome"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
