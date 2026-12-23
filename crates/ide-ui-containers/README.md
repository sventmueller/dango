# ide-ui-containers

The Containers panel (B33, E136) split off the app (E99): the containers, Compose projects, images and volumes of a Docker context as a tree, with their logs, shells, starting, stopping and removing, and the menu "Container". It reads Docker whether or not the folder is trusted, since Docker is the user's and not the folder's, and in a remote workspace on its server once the user let it run programs there (E216). It watches Docker's events from the first time the panel shows until its window closes. The commands, their reach and the tree live in `model.rs`, when to read and which answer still counts in `flow.rs`; neither knows AppKit.

The app holds the panels in its context as an `Rc<State>` and hands it to the functions of `lib.rs` (E143). The crate knows a window only as a workspace by its id, reaches it through `ide_ui_common::workspace_host` and `ide_ui_common::workbench`, and the rest of the app through its `Host`: `TrustHost` (whether a folder is trusted), `SidebarHost` (which panel shows, whether the user hid its symbol) and `OpenHost` (a terminal tab that runs a command, a browser tab for a port).

```mermaid
flowchart LR
    app["app: window opens, shows the panel"] -->|"attach, shown"| panel["ContainersPanel"]
    panel -->|"ide_docker"| docker["docker on this Mac or the server"]
    docker -->|"events, once shown"| panel
    menu["menu Container"] -->|"perform"| panel
    panel -->|"Host: open_passing, open_page"| tabs["terminal and browser tabs"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
