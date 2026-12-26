# ide-ui-ci

The CI panel (E12, E77, I8) split off the app (E99): the runs of HEAD on GitHub Actions or GitLab CI with their jobs and steps, logs in tabs, re-running, starting and cancelling runs and jobs, a failed job's log for an AI tab, the open merge requests or pull requests and issues, and the sign-in to the service through the browser or a device code. It talks to the service only for a folder the user trusts or a remote workspace that may run programs on its server (E22, E216), on its own lane of worker threads; tokens come from `ide_ci::Auth`, per host. The panel's logic lives in `ide_ci::panel` and the words in `model.rs`, which know no AppKit.

The app holds the panels and log tabs in its context as an `Rc<State>` and hands it to the functions of `lib.rs` (E143). The crate knows a window only as a workspace by its id, reaches it through `ide_ui_common::workspace_host` and `ide_ui_common::workbench`, and the rest of the app through its `Host`: `SidebarHost` (which panel shows, whether the user hid its symbol), `SettingsHost` (the CI page of the settings), `OrdersHost` (the Leitstand, which takes an issue as an order, E176) and `BrowserHost` (a browser tab). The app's Leitstand reads issues and publishes changes through `client`, `access`, `default_branch`, `remote_client` and `on_lane`.

```mermaid
flowchart LR
    app["app: window opens, shows the panel, trusts the folder"] -->|"attach, shown, trust_changed"| panel["CiPanel"]
    panel -->|"on_lane: load"| service["GitHub or GitLab"]
    service -->|"answer by the panel's handle"| panel
    panel -->|"a job"| log["LogTab"]
    panel -->|"Host"| host["sidebar, settings, Leitstand, browser tab"]
    leitstand["app: Leitstand"] -->|"client, on_lane"| service
```

The API is documented in [`src/lib.rs`](src/lib.rs).
