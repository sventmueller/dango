# ide-ui-connectors

The page "Konnektoren" of the settings (docs/phase-42.md): the list of services a server uses for its agents, the sheet that connects one, the view of one connection with its actions, permits and last uses, and the models the server asks by itself with the sheet that sets one up. The server keeps the connections and their secrets (`ide-connectors`); this crate asks it through its `Host`, which the app implements in `src/connectors.rs`, and lends it the browser of this Mac for a sign-in.

`found` reads what Claude, Codex and the app's own list for ACP agents have set up on this Mac, so that a click takes it over. `mailbox` knows the mail servers of the common providers and what each asks for before it takes a password; a mailbox, a feed, a database (`database`) and a web API are connections of the app itself and stand among the available services.

```mermaid
flowchart LR
    settings["settings window"] -->|"view"| page["ConnectorsPage"]
    page -->|"Host: ask, projects, find"| app["app"]
    app -->|"wire::Call"| server["ide-server"]
    page -->|"opens, waits for the return"| browser["browser"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
