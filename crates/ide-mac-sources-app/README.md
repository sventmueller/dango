# ide-mac-sources-app

The one program with macOS's leave for the user's messages, calendar, reminders and contacts (docs/phase-44.md, E640–E642, V8, R258). launchd starts it for the first message, so macOS counts the leave to it and not to the server, whose agents would share it. Before it reads anything it gives up the network, other programs and nearly every file. It answers only the server that launchd leads and that holds the socket of the user's data folder.

```mermaid
flowchart LR
    server["ide-server: link::Program"] -->|"XPC, signature checked on both sides"| service["link: service"]
    launchd["launchd"] -->|"starts"| run["run"]
    run --> hull["hull: Seatbelt"]
    hull --> service
    service --> caller["caller: job of launchd, holder of the socket"]
    caller --> desk["ide-mac-sources: Desk"]
    desk --> apple["apple: EventKit, Contacts"]
    window["window: choice of chats, log"] --> desk
```

`link` is also linked by the server's program, which has the other end of it. The binary `ide-mac-sources-hull-trial` tries inside the hull what must not work and belongs to `tests/hull`.
