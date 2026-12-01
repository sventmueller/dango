# term-ui

Copied from Dango at commit `01bba21a061a1ee15e24336c2bc9b3bd644b6d6c`: ide-ui-terminal (view, input, mouse, links, clipboard) and ide-ui-common/src/util (kit) (E2); at commit `041f7ca1995c632beed490f033756e12642b65a3` ide-ui-common's alert.rs, registry.rs (`Serial`, and `Registry` with `WorkspacePart` in place of `WindowPart`), ui_size.rs, style.rs, util/observe.rs, panel/ and file_outline.rs into `kit`, and window.rs cut to the workspace seam in `workspace_host` (E20, E21). P7 brings later changes of either side over; until then this copy is the one that changes here.

```mermaid
flowchart TB
    app["the app: tabs, panes, sidebar"] -->|"install(Host), WorkspaceHost"| host["Host: state, spawner, config, themes"]
    app -->|"a view in a pane"| view["TerminalView, main thread"]
    appkit["AppKit: keys, input methods, mouse, pasteboard, drops"] -->|"guarded: input, keys, mouse, clip"| view
    view -->|"Session::spawn with host().spawner()"| session["term-session Session"]
    view -->|"bytes: keys, mouse reports, pastes past paste_guard"| session
    session -->|"listener(Event) on the reader thread, main_soon"| view
    session -->|"files and pictures a program names"| loader["ViewLoader: this Mac only, sandboxed decoder"]
    view -->|"visible: Renderer and its sink; else drawRect with render::draw"| render["term-render"]
    session -->|"render_to_when_ready: a frame waits"| render
    view -->|"input field: complete_later, next_later"| suggest["term-suggest pool"]
    suggest -->|"main_soon"| view
    view -->|"changed(view, Change), opened(window id, Opened)"| host
    host --> app
```

