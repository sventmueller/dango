# ide-ui-automation

The Automation module (phase 41, E592 to E601): the panel beside the activity bar with what waits for the user, the automations of the window's workspace and the recurring orders of its workflow file, and the tab that sets an automation up and shows its runs. The server runs automations, on Linux as on a Mac, so they go on while Dango is closed; this crate only shows and changes them. What a row and a tab say lives in `lines.rs` and `model.rs`, which know no AppKit.

The app holds the panels, the open tabs and what is not saved yet in its context as an `Rc<State>`. The crate reaches the app through its `Host`: `ServerHost` (which server keeps the window's workspace, and the calls of `ide_automations::wire` to it) and `OpenHost` (the agent's tab, the order or the issue page a run leads to).

```mermaid
flowchart LR
    panel["AutomationPanel"] -->|"open, add"| tab["AutomationTab"]
    panel -->|"Host: ask"| server["server: automations"]
    tab -->|"Host: ask"| server
    server -->|"orders, released issues"| factory["Software Factory"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
