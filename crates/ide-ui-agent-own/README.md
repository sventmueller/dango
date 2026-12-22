# ide-ui-agent-own

The own agent's settings and what a thread of it starts with (E6, E99): the endpoints with their keys in the keychain, the default model, the user's prices, the rules stored per project and the folders its sandbox allows. Rules live in the user's settings, keyed by project, never in the project folder.

```mermaid
flowchart LR
    settings["settings page"] -->|"endpoints, model, prices"| own["own agent settings"]
    own -->|"keys"| keychain[("keychain")]
    own -->|"rules per project"| user[("user's settings")]
    thread["new thread of the own agent"] -->|"through Host"| own
    own -->|"model, rules, sandbox folders"| thread
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
