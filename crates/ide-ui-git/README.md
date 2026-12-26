# ide-ui-git

The Git panel of a workspace, the diff tab and the branch item of the toolbar. The crate knows a window only as a workspace by its id (`ide_ui_common::workspace_host::Workspace`) and reaches the app through its `Host`, which names the panel's place, the editors, the diff's font size and, with the features, threads and agent settings (E99). How an app's panel looks and when it reads git is a value, `Style`, that the host gives.

The panel is a view the app puts in place (`panel_view`, `panel_accessory`); a diff opens as a tab of the workspace. git runs always off the main thread and under the workspace's `ide_git::Policy`: with `Style::runs_untrusted` it runs neutralised in a workspace the user does not trust, else the panel asks for the trust and starts no git before it (E22). Destructive operations ask first (E27).

A diff shows its lines in one column or the old and the new state in two, as the user chose for all of them (E568). `show_file_history` opens the commits that changed a file with the diff of the chosen one beside them, where `offers_file_history` says it can (E567).

`review::ReviewDiff` is the diff tab's table in an acceptance mode, for a view the caller places (E224): files to collapse and mark as looked through, a checkbox per hunk that keeps or drops it, and the checker's findings under the hunk's header. It tells its caller what the user does through a `ReviewOwner` and builds rows only as they come on view.

The features are off by default: `secrets` for the check before a commit or a push, `messages` for commit messages written by a model through `ide-writer` (E88), `worktrees` for the section of the threads' worktrees (I1) and `selftest`. The worktree logic itself is `ide_git::thread_trees` (F49); a work order's worktree shows in the panel with only "Im Leitstand zeigen", which goes to the app through `Host::show_order` (F50).

```mermaid
flowchart LR
    app["app: panel's place, folder changes, trust, menu"] -->|"panel_view, changed, trust_changed, refresh"| panel["GitPanel"]
    panel -->|"run on the git lane under the workspace's Policy"| git["ide_git: status, log, stash, worktrees"]
    git -->|"answer by the panel's handle, main_soon"| panel
    panel -->|"Host: add_preview_tab, keep_tab"| diff["DiffTab in the workspace's tabs"]
    panel -->|"messages: message::source::PURPOSE"| model["ide_writer: own agent's provider or claude -p"]
    panel -->|"Host: style, save_below, open_thread, show_order"| host["the app's editors, threads and panels"]
    toolbar["toolbar_item"] -->|"copies the branch pull-down"| panel
```

The API is documented in [`src/lib.rs`](src/lib.rs) and [`src/host.rs`](src/host.rs).
