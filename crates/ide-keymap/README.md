# ide-keymap

The shortcut of every command in one table, without a window. The user overrides entries in `keybindings.json` in the app's data folder; the menu, the editor, the terminal and the debug panel read their shortcuts from here. Shared with Tapa (E204) through `ide-ui-common` and `ide-ui-editor`.

```mermaid
flowchart TB
    defaults["built-in table: command → shortcut"] --> keymap["Keymap"]
    file["keybindings.json in the data folder"] -->|"Keymap::load, problems reported"| keymap
    keymap -->|"Keymap::key(command)"| menu["menu, editor, debug panel"]
    keymap -->|"terminal_keys"| terminal["terminal key handling"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
