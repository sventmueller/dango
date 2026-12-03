# ide-workspaces

The model of an app's windows without AppKit: a window holds workspaces in the order the user keeps them, one of which shows; a workspace holds its tabs, each a window of the workspace's native tab group. The crate decides and the app carries out: what a close asks and ends, how the windows of a workspace come together as a tab group around the one in front, which tab and workspace come forward, which panel shows, what the sidebars follow and when the windows of a workspace off screen go. Where the apps differ, a `Policy` says how: a pinned first workspace, what the last tab does, whether the last window quits, whether workspaces can be turned off and where trust is kept.

```mermaid
flowchart TB
    app["app: its windows on screen"] -->|"ids, counts, what showed"| model["ide-workspaces"]
    policy["Policy of the app"] --> model
    model --> ordered["Ordered: workspaces of a window, tabs of a workspace"]
    model --> windows["Windows: workspaces that share one place"]
    model --> closing["closing: Window, LastTabClosed"]
    model --> groups["groups and tabs: order of a tab group, what comes forward"]
    model --> frames["frames: each tab's window, built or waiting"]
    closing -->|"what to do"| app
    groups -->|"what to do"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
