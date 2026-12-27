# ide-ui-lsp

The language servers of the editors (E10, E140): starting and installing them per folder and language, telling them every edit, and what their answers show in an editor: diagnostics, semantic colours, completion, hover, signature help, navigation, code actions, renaming, formatting, inlay hints and the status bar. Completion has a second source that needs no server and no trust, the snippets of `ide_snippets` (E544), read from their files on a disk lane. Agents ask the same servers through `agent_language`: a request starts the server it needs in a trusted folder, waits until it has indexed, and holds it for five minutes (E582). The protocol and the server registry are `ide_lsp`'s. The crate reaches an editor only through the `Editor` trait, which the app's text view implements, and the app through its `Host`; inlay hints go to the editor as `Hint`s, which it shows as its insets (E81, E144).

```mermaid
flowchart LR
    editor["app: editor (Editor trait)"] -->|"opened, edited, saved, scrolled, menu commands"| lsp["ide_ui_lsp"]
    lsp -->|"ide_lsp::Server on worker threads"| server["language server process"]
    server -->|"answers, main_soon by serial"| lsp
    lsp -->|"Host::find_editor(serial)"| editor
    lsp -->|"diagnostics, colours, popovers, Hint"| editor
    lsp -->|"Host: show_hierarchy, show_tools_page, tools_changed"| window["the app's windows"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
