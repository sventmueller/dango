# ide-settings-sync

The sync of the user's settings between their Macs (E114), without the file system: each Mac writes only a file of its own and reads everybody's, and the value with the greatest logical clock wins everywhere. The app reads and writes the files and says which settings take part. Shared with Tapa (E204).

```mermaid
flowchart LR
    own["this Mac's file"] --> round["round"]
    others["the other Macs' files"] --> round
    local["the settings file of this Mac"] --> round
    round -->|"what to write"| own
    round -->|"what to take over"| local
```

The API is documented in [`src/lib.rs`](src/lib.rs).
