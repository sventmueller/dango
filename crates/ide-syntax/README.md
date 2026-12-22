# ide-syntax

The Tree-sitter tree of one document (E233): folds, growing and shrinking the selection, the outline and the text objects of the Vim mode (E373, from each grammar's `queries/*/textobjects.scm`) for Rust, Go, TypeScript/TSX, JavaScript, Python and JSON, never colours. A parse runs off the main thread from the last tree and the edits since; an answer for an older revision only hands its tree on to the next parse. Documents above 2 MB are not parsed, and a parse that fails turns Tree-sitter off for its document.

```mermaid
flowchart TB
    editor["ide-ui-editor: structure.rs"] -->|"Syntax::edited(change)"| state[("Syntax: last tree, edits since, structure")]
    editor -->|"Syntax::job(text, revision)"| job["Job: old tree + InputEdits"]
    job -->|"ide_core::lane::WORK"| parse["parse: incremental Tree-sitter parse"]
    parse --> structure["Structure: folds, outline, text objects"]
    structure -->|"Answer, back on the main thread"| take["Syntax::take(answer, current revision)"]
    take --> state
    take -->|"stale revision: tree kept, no structure"| state
    state -->|"Syntax::discard: old trees"| drop["dropped on ide_core::lane::WORK"]
    state -->|"structure(), grow(), shrink()"| editor
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
