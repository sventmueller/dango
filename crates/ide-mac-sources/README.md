# ide-mac-sources

What the central workspace reads of the user's Mac (docs/phase-44.md, E640–E642): chats and messages of iMessage and WhatsApp, events, reminders and the name behind a number. The `Desk` answers fixed questions: each one is checked against the user's choice of chats and written into the log before an answer goes out. Nothing here deletes or sends, and no request changes the choice. A file laid out differently than expected is not read at all.

```mermaid
flowchart LR
    server["ide-server"] -->|"wire::Request"| desk["Desk"]
    desk --> choice["choice: released chats, protected keychain"]
    desk --> log["log: every query, sealed"]
    desk --> layout["layout: is the file as expected"]
    layout --> messages["messages: SQLite, read-only"]
    messages --> body["body: attributedBody"]
    desk --> people["people: number to name"]
    desk -->|"trait"| apple{{"apple: calendar, reminders, contacts"}}
    desk -->|"answer or refusal"| server
    window["window of the program"] -->|"choose"| desk
```

The feature `reader` holds what only the reading program needs, `testing` the artificial files and calendar of `stand_in`. The program itself is `ide-mac-sources-app`.
