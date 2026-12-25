# ide-ui-extensions

The settings of extensions and of the look for both apps (docs/phase-37.md): the page that finds, installs and removes extensions, the rows for theme, file icons and transparency with their preview, and the state of what is installed. Each app lays the rows out among its own settings and says through its `Host` what the user chose, how to store it and what an extension's code may do.

```mermaid
flowchart LR
    page["page: gallery, installed, search"] -->|"Shop, on a worker"| extensions[("ide-extensions: gallery and store")]
    extensions --> state["State: what is installed and used"]
    state -->|"on_change"| page
    state --> look["LookSettings: theme, file icons, transparency, preview"]
    look -->|"Host::show while dragging, Host::store"| host["the app: settings, windows"]
    page -->|"Host::rights, revoke, ending"| host
    state -->|"themes, icons, languages"| host
```

- **Models:** `model.rs`, `listing.rs` and `words.rs` hold what the page shows and says, and know no AppKit.
- **Offering:** `offer` brings the page up for one kind of extension, as the shortcuts beside a setting do.

The API is documented in [`src/lib.rs`](src/lib.rs).
