# ide-mac-control

How agents look at and use other apps of the user's Mac (docs/phase-45.md, E655–E664). Only the small program `ide-mac-control-app` does so, with the rights of macOS's that are its own; the server asks it over `ide-mac-helper`.

- `wire`: what the server asks the program and what it answers.
- `care`: which apps are left alone, and in which every step is asked for (E658, E659).
- `keys`: the keys an agent names, such as `cmd+shift+s`.
- `tree`: what an agent reads of an app's window.
- `settings`: what the user's own app asks its server.
- `stand_in`: artificial apps for tests.

```mermaid
flowchart LR
    app["user's app"] -->|"settings"| server["ide-server"]
    agent["agent"] -->|"mac_look, mac_click, …"| server
    server -->|"care: may it at all?"| server
    server -->|"wire"| helper["ide-mac-control-app"]
    helper -->|"care, keys, tree"| other["another app"]
```
