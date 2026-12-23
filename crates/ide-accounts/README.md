# ide-accounts

The agent accounts the user keeps in the app besides the agents' own logins (E238): whether the app offers them at all, their list per agent and the one new sessions run with, each in the settings, and an API key in the keychain. The app says what could not be kept and moves an account's configuration folder to the Trash.

```mermaid
flowchart TB
    app["app: settings page, new sessions"] -->|"add, rename, activate, remove"| accounts["ide-accounts"]
    accounts -->|"list and active one"| settings[("settings of this Mac")]
    accounts -->|"API key"| keychain[("SecretStore")]
    accounts -->|"Chosen; NotAdded, Removed"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
