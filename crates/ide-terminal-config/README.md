# ide-terminal-config

What a terminal reads of its app's settings (E14): the face, the themes, the cursor, the profiles and the key chords. The apps keep their settings themselves and hand them to the terminal as values through its `Host` (G9 in docs/phase-15.md).

The API is documented in [`src/lib.rs`](src/lib.rs).

```mermaid
flowchart LR
    file(["an app's settings file or store"]) -->|"serde"| config["Config: profiles, font, theme, cursor, terminal, input"]
    config -->|"profile(name): the profile's values over the app's"| profile["the settings of one session"]
    config -->|"face(name)"| face["the font face"]
    config -->|"Chord parses a key, KeyError says why not"| chords["key chords"]
    host["the app's Host of ide-ui-terminal"] -->|"hands out Config"| terminal["ide-ui-terminal, ide-ui-terminal-render"]
    config --> host
```
