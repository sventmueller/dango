# ide-automations

The automations a server without a Mac runs by itself (E574): scripts and prompts to an agent, when each is due in the machine's local time, the file that keeps them with their last run, and the messages a client asks for them with. It runs nothing; `ide-server` starts what the book says is due and tells it how each run ended.

An order can also go to another server this one is connected with (`Work::Distant`, docs/phase-44.md, E645); the run then names that server and learns only how the order stands there.

`templates` holds automations with connected services to fill in (docs/phase-42.md, E619): what the agent is asked, which sources the user has to pick and when it runs.

Two kinds of work belong to the central workspace alone (docs/phase-43.md, E631): a reminder, which only tells the user something, and a brief, a report for the user. They lie in a book of its own, which `Book::on_shelf` keeps wherever a `Shelf` puts it, sealed in this case.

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
