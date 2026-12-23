# ide-ui-files

The file list of a workspace: the folder tree of its base path, read one folder at a time on the disk lane as the user opens it, with a title row for a new file, a new folder and folding every folder, and a context menu for renaming, the Trash, the Finder and copying paths. A click opens a file in the preview tab, a double click in a tab of its own, and where the app has panes (`Style::panes`) Option-click opens it beside the document in front and Option-Shift-click in a pane the user picks (E145); the pointer over a file reads it ahead. What the menu means is decided in `ide_project::files_panel`. An app that shares its folder with other parts builds the `Folder` with a watcher of its own and hands it to `attach`; `panel_view` builds one that only the list uses, whose watcher runs while the list exists and refuses `/` and the home folder itself. The folder opens on a lane: when the disk takes long, `panel_view` has no view yet and `EventsHost::list_ready` says when it is there.

```mermaid
flowchart LR
    app["app: the panel or sidebar entry"] -->|"panel_view, attach, detach"| list["FileTreeSource with its page"]
    list -->|"expand and collapse on the disk lane"| folder["Folder: ide_project::Tree"]
    folder -->|"listings on the main thread"| list
    watcher["ide_project::Watcher"] -->|"Follower::apply"| folder
    watcher -->|"EventsHost::files_changed, git_changed, changed"| app
    list -->|"OpenHost::open_file, open_beside, open_in_pane, open_as_preview, open_in_browser_tab; EventsHost::list_ready"| app
```

The API is documented in [`src/lib.rs`](src/lib.rs) and [`src/host.rs`](src/host.rs).
