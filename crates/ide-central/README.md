# ide-central

The workspace with the role `central` (docs/phase-43.md, E620 to E631, E649) as far as it goes without a server and without a window: the file that keeps its id, whether it is on and which projects it sees, the overview of what waits for the user, runs and comes next, the conversation with the central agent, what it remembers, the drafts it writes for others, its reminders and reports, the quiet hours, the texts and tools its model gets, and the messages a client asks for all of it with.

It reaches nothing by itself: `ide-server` hands it the state of the projects, runs the model, carries out its tools and decides what needs a card of the user.

```mermaid
flowchart LR
    snapshot["ide-server-cloud: snapshot"] --> build["overview::build"]
    automations["ide-automations: AutomationList"] --> build
    book["Book"] -->|"which projects"| build
    build -->|"wire::CentralOverview"| server["ide-server: central"]
    history["History"] -->|"wire::Talk"| server
    memory["Memory"] -->|"wire::Memory"| server
    drafts["Drafts"] -->|"wire::Drafts"| server
    plans["Plans"] -->|"wire::Plans"| server
    build -->|"wire::Tasks"| server
    history --> prompt["prompt"]
    memory --> prompt
    prompt -->|"what the model is told"| server
    server -->|"add-on central"| app["app: model::groups"]
    book --> file[("server-central.json")]
    history --> vault["seal::Vault"]
    memory --> vault
    drafts --> vault
    plans --> vault
    vault --> files[("server-central/*.sealed")]
```

The conversation, the notes, the instructions, the drafts with their attachments, the reminders and the reports lie on disk only as the vault seals them; the key is among the secrets of the server. Only the calls of a client write the instructions; no tool leads to them. A draft leaves only by a call of a client too, at the revision that client saw, and only once: `Drafts` keeps on disk that it is on its way before anything is sent, so one cut off then ends as unclear and is never repeated. `Plans` is a book of `ide-automations` on a sealed shelf.

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.

At most one of the connected servers has a central workspace that works. `right` keeps on disk whether it is this one, and each step of a move to another server is there before it takes effect; `carry` picks what goes along and checks that all of it arrived.
