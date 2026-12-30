# ide-mac-helper

What the small programs in `Contents/Helpers` share that hold rights of macOS's the server must not have, since every agent it starts would inherit them (docs/phase-44.md, E640; docs/phase-45.md, E655).

- `link`: the way between the server and such a program over a service of launchd's, each side checking the other's signature with every message.
- `caller`: whether the process that asks is the one server launchd runs.
- `signed`: the signatures the sides ask of each other.
- `hull`: what a program gives up before it does anything.
- `bundle`: who a program is, and the texts of the app around it.

```mermaid
flowchart LR
    server["ide-server"] -->|"link::Program"| link["link::Service"]
    launchd["launchd"] -->|"starts on the first message"| helper["ide-mac-sources-app, ide-mac-control-app"]
    helper --> hull["hull: Seatbelt"] --> link
    link --> caller["caller, signed: who asks?"]
```
