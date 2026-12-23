# ide-browser

The browser tab without a window: what the text of the address field asks for, a page, a local file or a search, how two addresses compare, and the search engines with the setting that picks one. The tab itself is `ide-ui-browser`. Shared with Tapa (E204).

```mermaid
flowchart LR
    typed["text of the address field"] --> resolve["address::resolve"]
    engine["SearchEngine from the settings"] --> resolve
    resolve --> address["Address: page, file or search"]
    address --> tab["ide-ui-browser"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
