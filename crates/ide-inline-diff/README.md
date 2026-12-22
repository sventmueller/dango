# ide-inline-diff

What changed inside the lines of a diff (E344): the words that differ between a removed line and the added line paired with it, and blocks of lines that moved elsewhere instead of being removed and added. Ranges are byte ranges into the line texts given; each view maps them onto what it shows. Shared with Tapa (E204).

```mermaid
flowchart LR
    view["diff views: editor, Git, agent cards"] -->|"removed and added lines of a hunk"| pair["pair lines"]
    pair -->|"paired lines"| words["differing words as byte ranges"]
    view -->|"all hunks of a diff"| moved["blocks that moved"]
    words --> view
    moved --> view
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
