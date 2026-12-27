# ide-automations

The automations a server without a Mac runs by itself (E574): scripts and prompts to an agent, when each is due in the machine's local time, the file that keeps them with their last run, and the messages a client asks for them with. It runs nothing; `ide-server` starts what the book says is due and tells it how each run ended.

```mermaid
flowchart LR
    client["app: window of a server"] -->|"wire::Call"| server["ide-server"]
    server -->|"set, switch, remove, begin, end"| book["Book"]
    book -->|"take_due, next"| server
    schedule["Schedule"] -->|"next"| book
    book -->|"automations and last runs"| file[("server-automations.json")]
    book -->|"wire::AutomationList"| server
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
