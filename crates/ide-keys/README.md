# ide-keys

Keys, mouse, paste and focus as the bytes a terminal program reads, for the views of a terminal on the Mac and the iPhone and for the server that types for one (docs/phase-33.md, E506). What a key becomes depends on the modes the program switched on, which `InputModes::of` reads from the screen `ide-vt` keeps; the kitty keyboard protocol is among them. The crate knows no window and no PTY, and Tapa builds it too.

```mermaid
flowchart LR
    screen[("ide-vt Terminal")] -->|"InputModes::of"| modes["InputModes"]
    modes --> encode
    key["key, mouse, wheel, paste, focus of a view"] --> encode["encode_key, encode_mouse, encode_wheel, encode_paste, encode_focus"]
    encode -->|"bytes"| program(["program in the terminal"])
    modes -->|"restoring"| late["a view that joins late"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
