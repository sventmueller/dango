# ide-companion-ios

The companion app on the iPhone in UIKit through objc2: a navigation stack from the workspaces of the user's Macs to a workspace's sessions and on to one session's facts. It builds for iOS only; on the Mac its program just says so. `cargo xtask companion` builds it for the simulator, bundles it with the Mac app's translations, starts it and can take a screenshot or open a given screen with `--open <workspace>[/<session>]`; `--check` runs clippy on it for the simulator, the only place its code is compiled.

```mermaid
flowchart LR
    main["main: UIApplicationMain"] --> scene["SceneDelegate: window and navigation controller"]
    scene --> list["WorkspacesController: one section per Mac"]
    list -->|"tap or -open"| sessions["SessionsController: Terminal, Agents, Orders"]
    sessions -->|"tap or -open w/s"| detail["DetailController: status, kind, command or step, folder"]
    model[["ide-companion: Source, macs, sections"]] --> list
    model --> sessions
```
