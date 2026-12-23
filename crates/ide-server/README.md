# ide-server

Dango's background server (docs/phase-22.md, E287–E298): the work that outlives the app. On the Mac it runs inside `Dango Server.app` behind a menu bar item, on Linux as the `ide-server` binary. The `Hub` holds the connected clients, the terminals (PTY and a bounded byte log the app replays when it attaches again), the agent sessions in an `ide_session::Registry` numbered after `ide_wire::SERVER_SESSIONS`, the list of workspaces it owns with their ids, order and trust, which every client changes through `ide-wire` calls and `ide-server workspace` (docs/phase-25.md), and their tabs in `server-state.json`, the network listener with its paired devices, and on the Mac the Software Factory and the iPhone bridge the server app installs. A session runs on when its client goes; the server parks a resting one nobody follows, posts "finished" and "waiting" itself while no Mac client is there, and asks the newest Mac client back (a request of the server, `ide_wire::Call::Addon`) for what only the app has, with a fixed fallback when none answers.

```mermaid
flowchart LR
    app["the app (src/server_link.rs, ide-server-sessions)"] -->|"Unix socket, ide-wire"| connection["connection: one thread per client"]
    remote["a Mac or iPhone over Tailscale or an ssh tunnel"] -->|"TLS, ide-wire-net"| net["net: listener on loopback and tailnet, devices.json"]
    net --> connection
    bridge["ssh … ide-server bridge"] -->|"stdio"| connection
    connection --> hub{{"Hub"}}
    hub --> terminals["terminals: PTY, byte log, ide-vt"]
    hub --> agents["agents: one thread owns the Registry; keepers, parking, notices"]
    hub --> tabs["tabs: workspaces and tabs, server-state.json"]
    hub --> factory["factory: the server app's Software Factory (Mac only)"]
    hub --> cloud["cloud: the iPhone bridge over the server app's CloudKit (Mac only)"]
    agents -->|"feed/fed, window and orders questions"| app
```

The binary's commands are in [`src/main.rs`](src/main.rs), the hub in [`src/hub.rs`](src/hub.rs).

This crate keeps the hub, the connections, the command line and what reaches the hub directly: the agent sessions' registry, the terminals, the iPhone bridge's handlers and the opening of tabs. What needs no hub lives in crates of its own, which this one composes and re-exports under the old paths (`ide_server::Client`, `ide_server::net`, `ide_server::grant`, `ide_server::factory`, `ide_server::cloud::Store`): `ide-server-common` (where a connection comes from, the lists read by revision, the journal, message limits and order, the seats of a listener), `ide-server-client` (the `Client` and the handover to 1.0.48), `ide-server-net` (the TLS listener, its devices and their admission, dialing a remote server, grants), `ide-server-factory` (the Software Factory's runtime and services), `ide-server-agents` (the kept prompts and the calls that run once), `ide-server-cloud` (the bridge's store, receipts, commands run once and thread views) and `ide-server-tabs` (the workspaces and tabs and `server-state.json`). Only the connections, the start of the iCloud bridge and the command line know the hub: the listener, the factory, the registry of the sessions, the terminals and the iPhone bridge each reach it through a `Host` trait of their own, which `src/serve.rs` and `src/hub/` implement, so the modules of this crate depend on each other in one direction only.
