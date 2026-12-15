# ide-layout

The window tabs of a project's window, their panes and the documents they show (E60, E145), kept per project in the app's data folder rather than in the project, since a layout is the user's and not the repository's. The pane tree itself is `ide_core::panes`; this crate stores it, with the migrations of older layout files.

```mermaid
flowchart TB
    window["window: tabs, panes, documents"] -->|"PaneTree::to_layout"| layout["Layout of Tab"]
    layout -->|"save"| store["ide_core::store: layout file per project in the data folder"]
    store -->|"load, migrations of older versions"| layout
    layout -->|"PaneTree::build, Tab::read"| window
    parts["panels and other parts"] -->|"save_part, load_part"| store
```

The API is documented in [`src/lib.rs`](src/lib.rs).
