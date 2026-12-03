# ide-restore

What the restore keeps of the windows: each window's frame and sidebar, its workspaces in their order with the one that shows, and for each workspace its folder, name, trust, tabs and panes, the groups dragged out of its tab group, and its agent, browser and editor tabs. An app whose tabs live in a layout file per folder keeps only what each tab shows, by which the copies of unsaved text are found again. The app hands a `Sealer` to write and read it; one seals it with a key from the keychain, the other stores it plain. A state that no longer opens is set aside before anything writes over it.

```mermaid
flowchart TB
    app["app: its windows and workspaces"] -->|"Saved"| write["store::write"]
    write -->|"Sealer::seal"| file[("state file in the data folder")]
    file -->|"store::load"| open["Sealer::open"]
    open -->|"NotNow: kept for the next start"| app
    open -->|"read: layout 1 and 2"| saved["Saved"]
    open -->|"unreadable"| aside[("file.unreadable-n")]
    saved --> app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
