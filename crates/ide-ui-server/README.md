# ide-ui-server

The server app's menu bar item (docs/phase-22.md, E287, E295): the `NSStatusItem` of `Dango Server.app`, whose menu opens on a left and a right click and shows the server's state and the entries to open Dango, open the server settings, restart and quit. Quitting or restarting while agents work, agents run in terminals or orders run asks first, in the words of the app's own quit question, with the confirming button marked destructive. The item reaches the server only through its `Host`, which `src/server_app_main.rs` implements.

```mermaid
flowchart LR
    click["left or right click on the item"] --> menu["MenuBar: state, entries"]
    menu -->|"Dango öffnen, Einstellungen"| host{{"Host"}}
    menu -->|"Neu starten, Beenden"| busy{"Host::running empty?"}
    busy -->|"yes"| host
    busy -->|"no"| alert["alert: Abbrechen on Return, destructive confirm"]
    alert -->|"confirmed"| host
    host -->|"Host::restart, Host::quit"| server["the server app: Hub::end"]
    server -->|"clients changed"| menu
```

The item and its host are in [`src/lib.rs`](src/lib.rs).
