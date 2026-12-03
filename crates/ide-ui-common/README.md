# ide-ui-common

What the AppKit parts of Dango and Tapa share (E99, E204): helpers that build controls, menu items, alerts and Auto Layout constraints, the panels' outline views and the objects that stand for their rows, notifications that name workspace and tab and show also while the app is in front (I9, E206), hops to the main thread, callbacks that contain a panic, reports to the system log, one undoable step in a text view, the interface's text size, sizes, fonts and colours with the contrast rules of agent accents (E66, `style`, `colour`), ids for open objects (`registry`), and the workspace as the UI crates reach it (`workspace_host`): a handle by `WorkspaceId` whose calls go to the `WorkspaceHost` the app installs, with the tabs, their `AgentStatus`, trust, notices and the login shell's environment. In Dango a workspace is one folder window (E202) and carries the window's number; what only Dango's windows add, the panels beside the activity bar, the inspector, preview tabs, the shortcuts and whether the app quits, is `workbench` with its own `WorkbenchHost`, which Tapa never installs (phase 15, G6). Tapa's copy in `ide_ui_terminal::kit` and `ide_ui_terminal::workspace_host` went back into this crate in phase 15 stage 2 (d); Tapa builds it from `../dango/crates` and takes its texts from `strings/`. It holds no state of its own beyond the colour caches, the two install-once hooks and the count of notifications; the other UI crates of both apps and the terminal's `ide-ui-terminal` build on it.

```mermaid
flowchart LR
    worker["worker thread"] -->|"main_soon, main_after, main_on_run_loop"| main["main thread"]
    appkit["AppKit callback"] -->|"guarded: a panic gives the fallback"| code["app code"]
    code -->|"item, tagged, submenu, symbol_button, set_action"| controls["NSMenuItem, NSButton"]
    code -->|"alert::Alert: buttons with roles, run_modal or sheet"| alert["NSAlert"]
    code -->|"activate, pin_edges, pin_inset, pin_sides, center_in"| constraints["NSLayoutConstraint"]
    outline["NSOutlineView"] -->|"panel::RowItems: one RowItem per key, pruned with keep"| code
    code -->|"diag::report"| log["system log (Console.app)"]
    code -->|"notify::post, none during self-tests"| notifications["UNUserNotificationCenter"]
    code -->|"undo_step"| undo["NSUndoManager group"]
    code -->|"style::accent(base)"| accent{"contrast with the ground"}
    accent -->|"3:1, with Increase Contrast 4.5:1"| color["dynamic NSColor per appearance"]
    ui["UI crate"] -->|"Workspace: Tabs, TabDecor, Trust, Notices, Files"| seam["WorkspaceHost"]
    seam -->|"installed by"| apps["Dango's src/host.rs, Tapa's src/agent/workspace_host.rs"]
    dangoui["Dango-only UI crate"] -->|"Panels, Inspector, WorkbenchTabs"| workbench["WorkbenchHost"]
    workbench -->|"installed by"| dango["Dango's src/host.rs: workspace_of(window), window_of(workspace)"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
