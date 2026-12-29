# ide-connectors

The services a server uses for its agents (docs/phase-42.md): MCP servers, web services, programs, mailboxes, feeds and databases, connected once and used by every agent through the server's own tools, so that no agent ever sees a key.

- `recipe`, `recipes/*.toml`: what is known of a service before anyone connects it, and how its actions are judged. A new one is offered only once its `checked` is true, after it signed in, read and wrote with a real account; docs/phase-42.md names the sources and what each still lacks.
- `desk`: the connections of a server, connecting and using them; `book` and `vault` keep them and their secrets.
- `rights`: who may use what and when the user is asked. `marks`: whose content stands in a thread.
- `blocks`: the signed list of blocked recipes, and what pauses while no fresh one comes.
- `mcp`, `web`, `address`, `signin`: speaking with a service.
- `mail`: the user's mailbox, read over IMAP without changing it and sent from over SMTP, always encrypted; its tests speak with servers of their own on the loopback.
- `sql`: PostgreSQL servers and SQLite files, read in a way the database itself keeps from changing anything; only one the user connected as writable has an action that does. Its tests speak with a scripted server on the loopback and with files of their own.
- `examples/check.rs`, `recipes/seen.json`: what `cargo xtask connectors-check` compares the services of the recipes with.
- `wire`: what a client asks, which the settings' page (`ide-ui-connectors`) shows.

```mermaid
flowchart LR
    page["app: settings page"] -->|"wire::Call"| server["ide-server"]
    agent["agent's thread"] -->|"tools of the server"| server
    server --> desk["Desk"]
    desk -->|"rights, marks"| server
    desk -->|"connections and uses"| book[("connections.json")]
    desk -->|"keys and sign-ins"| secrets[("keychain or files")]
    desk --> service["service"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
