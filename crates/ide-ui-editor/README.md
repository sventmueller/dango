# ide-ui-editor

A file of a workspace in a tab: a TextKit 2 text view over one `ide_document::Document`, with syntax colours lexed in slices, folds, further carets, Vim's keys through `ide-vim` (E105), the `.editorconfig` indentation, change marks against the last commit read with splat-git, the bar about a file that changed on disk or holds conflict markers, the comparison of disk and editor, copies of unsaved text against a crash, and in Markdown the Format menu, the format bar (E195), pasting rich text as Markdown and "In Splat öffnen". Reads and writes go to the disk lane; the main thread waits a frame at most.

The app keeps the editors' `State`, built beside the states of git, the language servers, the exports and the dictation, and hands it to every call. It installs a `Host` with their `Settings`, a `Style` (canonical paths, a format bar in every editor, fixed insets) and the place of the copies, which may be sealed; its `Tools` add what only an app with a debugger, tests and a navigation history has. Everything else of a workspace is reached through `ide_ui_common::workspace_host`. Features, all off by default: `lsp` (language servers, inlay hints and diagnostics at the line's end), and on top of it `prediction` (E92) with `rewrite` on top of that (E571), `blame` (E86), `minimap` (E107) and `sticky` (E108); `export` (PDF, HTML and Word), `dictation` and `selftest`. What such a part adds to an editor it adds through the trait `Extra`; without `lsp` only the status bar has a stand-in, `src/off/status.rs`.

With `rewrite`, "Mit AI umschreiben …" opens a panel under the selection for an instruction; the model's answer, through `ide-writer`, shows in it as a diff while it arrives, and only taking it changes the document, as one undo step. `held::rewrite` is the model without AppKit (`flow` with the states of a request, `place`, `diff`) and the panel's view, `rewrite` connects them with the editor.

```mermaid
flowchart LR
    app["app: tabs, menus, settings, restore"] -->|"open_tab, may_close, settings_changed, bring_back"| editor["EditorTextView in a tab"]
    editor -->|"Document::apply per edit"| doc["ide_document"]
    editor -->|"reads and saves on the disk lane"| disk[("the file")]
    editor -->|"copies on their own lane"| copies[("the place CopiesHost::copies names")]
    editor -->|"Tabs, Trust, Files"| workspace["ide_ui_common::workspace_host"]
    editor -->|"Host: settings, style, saved, edited, toggle_preview"| app
    editor -->|"Tools: gutter marks, tests, hover, menu items"| app
    editor <-->|"feature lsp: Editor"| lsp["ide-ui-lsp"]
    editor -->|"feature rewrite: instruction, passage and 200 lines around it"| writer["ide_writer"]
    files["the app's file watcher"] -->|"files_changed, git_changed"| editor
```

The modules form layers without a cycle, listed at the top of [`src/lib.rs`](src/lib.rs): state without an editor, the view that holds it, the parts over the view, and the wiring that connects them.

The API is documented in [`src/lib.rs`](src/lib.rs) and [`src/host.rs`](src/host.rs).
