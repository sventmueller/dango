# ide-settings-files

This Mac's side of the settings sync (B28, E112–E114): what its settings file and `keybindings.json` hold, the files of the shared folder a round reads and writes, and this Mac's id. A file that cannot be read holds nothing the sync may conclude from, so its settings wait until it can be read again (E508). How a file in iCloud Drive is read and written is the app's; what a round decides is in `ide-settings-sync`.

```mermaid
flowchart TB
    files[("settings.json, keybindings.json")] --> local["Local"]
    folder[("shared folder")] -->|"read, given by the app"| round["round_in"]
    local --> round
    round -->|"ide_settings_sync::Round"| decided["Decided"]
    decided -->|"write_own"| folder
    decided -->|"changes"| app["app"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
