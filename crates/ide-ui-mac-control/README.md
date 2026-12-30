# ide-ui-mac-control

The page "Mac-Bedienung" of the settings (docs/phase-45.md, E655–E662). It switches the use of other apps on, says which of macOS's rights are missing, takes back what the user allowed for good and shows the last steps of the agents.

```mermaid
flowchart LR
    settings["settings window"] -->|"view"| page["ControlPage"]
    page -->|"Host: setup, set_up, open_settings"| app["app"]
    page -->|"Host: ask"| app
    app -->|"settings::Call"| server["ide-server"]
    server -->|"XPC"| helper["ide-mac-control-app"]
    app -->|"changed()"| page
```

`words` decides what a row says, without AppKit, so its tests need no window.
