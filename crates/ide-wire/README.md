# ide-wire

The protocol between Dango's clients and its background server (docs/phase-22.md, E292, E293): messages framed with `Content-Length` as in `ide-rpc`, a handshake with the version range, the server's instance and the client's kind, then calls with ids, their replies and the server's events. Locally it runs over a Unix socket in a 0700 folder, which both sides check for the same user; `Endpoint` falls back to the temporary folder when the path is too long for a socket and takes a lock before `bind`, so a second server never removes the first one's socket. Payloads that carry sessions, threads or orders cross as JSON text, since their maps have keys JSON objects cannot hold. Since protocol 2 the server owns the list of workspaces (docs/phase-25.md, E379): `Workspaces`, `CreateWorkspace`, `RemoveWorkspace`, `RenameWorkspace`, `MoveWorkspace`, `TrustWorkspace` and `BrowseFolders`, renaming and moving at the revision the client read, and `WorkspacesChanged`, which only clients of protocol 2 get.

```mermaid
flowchart LR
    client["client: the app, ide-server's CLI, the ssh bridge, the iPhone"] -->|"Hello: kind, versions"| endpoint["Endpoint: 0700 folder, lock, socket"]
    endpoint -->|"same_user (getpeereid)"| server["the server's hub"]
    server -->|"Welcome: instance, version"| client
    client -->|"Message::Call { id, call }"| server
    server -->|"Message::Reply { id, reply }"| client
    server -->|"Message::Event: terminal bytes, SessionFed, Ask, Factory, TabsPending"| client
    client -->|"Call::Answer to an Ask"| server
```

The messages are in [`src/message.rs`](src/message.rs), the network settings and devices in [`src/network.rs`](src/network.rs).
