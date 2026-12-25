# ide-extensions

Extension packages without a window: finding them in the gallery (E533), installing them from there, a folder, an archive or a git address (E534, E535), and the store both apps share (E536). It reads what a package holds: colour themes, file icons and, with the feature `languages`, snippets and languages. Nothing here runs code of a package; `Package::carries_code` only says that it brings some (E551).

```mermaid
flowchart LR
    gallery["Gallery: the list, searched and filtered"] -->|"Source::Gallery"| installer
    other["a folder, an archive, a git address"] --> installer["Installer: fetches and unpacks in a folder of its own"]
    installer -->|"checked whole: manifest and limits"| store[("Store: one folder per version, shared by the apps")]
    installer -->|"anything wrong"| kept["Error: the version in use stays"]
    store -->|"installed, chosen per app"| package["Package: themes, file icons, snippets, languages"]
    package --> ui["the settings, the painting, the language support"]
```

- **Untrusted:** number, size and paths of a package's files are limited, and its links are not followed.
- **Shared:** what an app uses is recorded per app, so removing a package in one leaves it to the other as long as that one uses it.
- **Threads:** everything reads the disk or the network and belongs on a worker thread.

The API is documented in [`src/lib.rs`](src/lib.rs).
