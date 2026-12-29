# ide-ui-automation

The Automation module (phase 41, E592 to E601): the panel beside the activity bar with what waits for the user, the automations of the window's workspace and the recurring orders of its workflow file, and the tab that sets an automation up and shows its runs. The server runs automations, on Linux as on a Mac, so they go on while Dango is closed; this crate only shows and changes them. What a row and a tab say lives in `lines.rs` and `model.rs`, an automation while it is edited in `draft.rs`, what one with connected services uses in `services.rs`, what a template needs of a server in `needs.rs`, and the fields of an action's JSON schema in `arguments.rs`; none of them knows AppKit.

A new automation begins empty or with a template of `ide_automations::templates`: `template_sheet.rs` shows what each needs and what is missing, and the tab opens filled in, with a row for each place that has no source yet. An automation with connected services has a trial, which sends nothing; switching one on that no run ended well of asks once (`switch.rs`).

The app holds the panels, the open tabs and what is not saved yet in its context as an `Rc<State>`; panels and tabs know each other only through `shared.rs`, which keeps the drafts and says when one of them changed something. The crate reaches the app through its `Host`: `ServerHost` (which server keeps the window's workspace, and the calls of `ide_automations::wire` to it), `ServicesHost` (the services and models that server has connected, by the calls of `ide_connectors::wire`, and their page in the settings) and `OpenHost` (the agent's tab, the order or the issue page a run leads to).

```mermaid
flowchart LR
    panel["AutomationPanel"] -->|"open, add"| tab["AutomationTab"]
    panel -->|"Host: ask"| server["server: automations"]
    tab -->|"Host: ask"| server
    server -->|"orders, released issues"| factory["Software Factory"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
