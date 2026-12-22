# ide-ui-agent-composer

The composer of the agent tab (E99): its text field with chips for attachments and `@` mentions, the suggestions of commands, files and mentions under it, and dictation into it. The crate reaches the app through its `Host`: the files of a workspace that match a mention, what a prompt takes from the workspace and the app's dictation.

```mermaid
flowchart LR
    user["user types"] --> field["field: text, chips"]
    field -->|"@ or /"| suggest["suggest"]
    suggest -->|"files, mentions through Host"| host["Host: the app"]
    suggest -->|"pick"| field
    host -->|"dictated text"| dictated["dictated"] --> field
    field -->|"send"| tab["agent tab: prompt"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
