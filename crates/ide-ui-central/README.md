# ide-ui-central

What the app shows of a server's central workspace (docs/phase-43.md): the conversation in its fixed tab, the overview in the inspector, the tabs of a draft, of the tasks and of the automations, and the page "Zentrale" of the settings. `ide-central` decides what an entry says; this crate draws it, asks the app through its `Host` and never names a window or a server itself.

```mermaid
flowchart LR
    window["fixed tab of a window"] --> overview["OverviewView"]
    settings["settings window"] -->|"view"| page["CentralPage"]
    overview -->|"Host: page, open, choose_projects"| app["app"]
    page -->|"Host: ask, refuses"| app
    app -->|"wire::Call"| server["ide-server"]
    app -->|"changed()"| overview
```

The views of drafts, tasks and automations read what they show themselves, when they come into view and whenever the app says that it changed (`drafts_changed()`, `plans_changed()`, `changed()`). What the user typed into a draft and the server does not have yet lies with the app (`Host::keep_edits`), so a closed tab loses nothing.

While the server that has the central workspace cannot be asked, `Host::away()` says why, and every view shows that in place of its content (`away.rs`).

The overview fits any width: its column is at most 620 points wide and centred, and texts wrap where it is narrower.
