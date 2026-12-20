# ide-server

Dango's background server (docs/phase-22.md, E287–E298): the work that outlives the app. On the Mac it runs inside `Dango Server.app` behind a menu bar item, on Linux as the `ide-server` binary. The `Hub` holds the connected clients, the terminals (PTY and a bounded byte log the app replays when it attaches again), the agent sessions in an `ide_session::Registry` numbered after `ide_wire::SERVER_SESSIONS`, the list of workspaces it owns with their ids, order and trust, which every client changes through `ide-wire` calls and `ide-server workspace` (docs/phase-25.md), and their tabs in `server-state.json`, the network listener with its paired devices, and on the Mac the Software Factory and the iPhone bridge the server app installs. A session runs on when its client goes; the server parks a resting one nobody follows, posts "finished" and "waiting" itself while no Mac client is there, and asks the newest Mac client back (a request of the server, `ide_wire::Call::Addon`) for what only the app has, with a fixed fallback when none answers.

```mermaid
flowchart LR
    app["the app (src/server_link.rs, server_agents.rs)"] -->|"Unix socket, ide-wire"| connection["connection: one thread per client"]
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
