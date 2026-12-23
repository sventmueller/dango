# ide-ui-tests

The Tests panel (B27, E110, E111) split off the app (E99): the tests `ide_test` finds in a trusted folder as a tree, running one, a file's, a group's or all of them with their results, debugging one through the Debug panel, and the symbols in the editor's gutter that run or debug the test at their line. In a remote workspace it lists and runs the tests on the server once the user let it run programs there (E216). The rows' commands, the summary and the gutter's marks live in `model.rs`, when to list, run and tell in `flow.rs`; neither knows AppKit.

The app holds the panels in its context as an `Rc<State>` and hands it to the functions of `lib.rs` (E143). The crate knows a window only as a workspace by its id, reaches it through `ide_ui_common::workspace_host` and `ide_ui_common::workbench`, the editors through `ide_ui_editor` and the debugger through `ide_ui_debug`; of the rest of the app it needs only `TrustHost`, whether a folder is trusted (E22).

```mermaid
flowchart LR
    app["app: window opens, trusts the folder"] -->|"attach, trust_changed"| panel["TestsPanel"]
    panel -->|"ide_test: discover, run"| process["test runner on this Mac or the server"]
    process -->|"results"| panel
    gutter["editor gutter"] -->|"gutter_mark, gutter_click"| panel
    panel -->|"debug"| debug["ide_ui_debug"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
