# ide-servers

The servers the app is a client of (docs/phase-25.md, E385): the ones the user added with where each stands and how one is reached over ssh, the workspaces this Mac's server lists, why a call has no answer, and what runs in front in the server's terminals. The app opens the connections, runs the calls and shows the lists.

```mermaid
flowchart TB
    app["app: connections, sidebar"] -->|"what a server answered"| added["added: Servers, Reach"]
    app --> connect["connect: over ssh"]
    connect -->|"Mismatch, Lost"| added
    app -->|"this Mac's list"| listed["listed: Lists, names on their way"]
    app -->|"programs in front"| terminals["terminals: Fronts"]
    added -->|"sections, state"| app
    listed -->|"what to open, name or leave out"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
