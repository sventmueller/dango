# ide-theme

Colour themes of both apps without a window (E538): the roles a view paints with, the value a theme gives each, what stands in where it names none, the colours of code by dotted name (E540), and the contrast text keeps on its ground (E541). The crate reads no files and knows no AppKit; `ide-ui-common` turns its colours into those of the system.

```mermaid
flowchart LR
    file["a theme file's JSON"] -->|"themes()"| theme["Theme: roles, ANSI colours, accents, code"]
    choice["Choice: which theme, following macOS or not"] -->|"wanted(dark)"| theme
    theme -->|"color(Role): own value, else its stand-in, kept readable"| paint["ide-ui-common: paint"]
    theme -->|"code(name): keyword.control, then keyword"| paint
    transparency["Transparency per Area"] -->|"grounds, most_transparent"| paint
```

- **Untrusted:** a theme file is somebody else's data; a value that is no colour is left out, and the role takes its stand-in.
- **Transparency:** `Theme::most_transparent` says how far an area may go before its text falls below the contrast wanted.

The API is documented in [`src/lib.rs`](src/lib.rs).
