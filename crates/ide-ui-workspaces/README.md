# ide-ui-workspaces

The workspaces on screen, in the two forms the apps show them. `Sidebar` is a window's sidebar of workspaces: each row a workspace with its name, base folder and branch, a dot while its agents work or wait for the user, and the switches of its panels, which take the list's place with the way back above them; rows are renamed in place and dragged into another order, and the settings button sits at the foot. `panel::WorkspacesPanel` is the workspaces panel among a folder window's panels: the workspaces that share the window's place, a click shows one, dragging orders them, the context menu renames, reveals, copies the path and removes, and "+" offers the recent folders. `swap` brings a workspace's native tab group back out of sight at the place of the one that shows and takes that off screen, which both kinds of window do; `reports` decides whether a tab's notification stays away. The model behind them is `ide-workspaces`; the app reaches its windows through the panel's `Host`.

```mermaid
flowchart TB
    app["app window"] -->|"rows: Workspace"| sidebar["Sidebar: rows, rename, reorder, panels, footer"]
    sidebar -->|"picked, renamed, moved, RowAction"| app
    app -->|"RowsHost::rows"| panel["panel::WorkspacesPanel"]
    panel -->|"Host: show, rename, move_to, remove, open"| app
    panel -->|"branch_of on the disk lane"| model["ide-workspaces"]
    app -->|"tab windows of two workspaces"| swap["swap: place, regroup, hide, still"]
    swap -->|"NSWindow tab groups"| screen[("screen")]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
