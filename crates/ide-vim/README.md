# ide-vim

Vim's modes, keys, motions and operators for the editor (E104–E106), without AppKit and the only crate that knows `modalkit`. A `Vim` keeps a copy of an editor's text with LF line ends, lets `modalkit`'s Vim keys and `EditBuffer` carry out motions, operators, text objects, registers, marks, visual mode, `.` and macros on it, and hands back each change as one replacement by line and column in characters, which the editor applies to its own document. Undo, redo, saving, closing and indenting go to the editor as effects; `/`, `?`, `n`, `N`, `*` and `:s` search with Rust's regular expressions. `modalkit` comes as a copy under `vendor/` with `ropey` without its default `unicode_lines`, so that `ide-document` keeps its rule for line breaks (F1).

The terminal's input field and copy mode (`ide-ui-terminal`) and Tapa's editor use it too: Tapa's copy `term-vim` merged back into it in phase 15 stage 2a (E204), bringing `Vim::replace_lines`, which keeps the mode, cursor and selection on their lines when a terminal's history drops its oldest.

```mermaid
flowchart TB
    keys["editor: keys in Normal, Visual and Replace mode"] -->|"Vim::key"| machine["modalkit's Vim keys"]
    machine -->|"actions"| buffer["EditBuffer on the copy"]
    machine -->|"undo, redo, indent"| effects["Effect for the editor"]
    keys -->|"/ ? : n N *"| search["search: Rust regex, Ex commands"]
    buffer -->|"rope before and after, leaf by leaf"| diff["Replacement by line and column"]
    diff -->|"Outcome"| editor["editor applies it to its document"]
    editor -->|"Vim::resync after the agent's or the file's change"| buffer
    terminal["terminal: input field, copy mode"] -->|"Vim::replace_lines when the history drops lines"| buffer
```

The API is documented in [`src/lib.rs`](src/lib.rs).
