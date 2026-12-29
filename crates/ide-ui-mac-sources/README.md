# ide-ui-mac-sources

The page "Mac-Quellen" of the settings and the sheet over a reply the central workspace wrote (docs/phase-44.md, E640–E642). It shows how the sources stand and which rights are missing; what is in them never reaches the app, and the chats are chosen in a window of the program that reads them.

```mermaid
flowchart LR
    settings["settings window"] -->|"view"| page["SourcesPage"]
    page --> sheet["draft sheet"]
    page -->|"Host: setup, set_up, open_settings"| app["app"]
    page -->|"Host: ask"| app
    sheet -->|"Host: open_draft"| app
    app -->|"settings::Call"| server["ide-server"]
    server -->|"XPC"| helper["ide-mac-sources-app"]
    app -->|"changed()"| page
```

`words` decides what a row says, without AppKit, so its tests need no window.
