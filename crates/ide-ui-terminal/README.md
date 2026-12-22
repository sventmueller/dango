# ide-ui-terminal

The terminal view of both apps: input, keys, mouse, links and the clipboard over an `ide-terminal` session. The terminal of both apps (phase 15, E204), moved here from Tapa with its history; the decision numbers in this README are Tapa's plan's. It builds on `ide-ui-common`'s AppKit shorthands and window seam (`workspace_host`), never the other way. `environment_for` gives an agent in a remote workspace the login shell's environment with the stand-ins of the remote programs.

```mermaid
flowchart TB
    app["the app: tabs, panes, sidebar"] -->|"install(Host), WorkspaceHost"| host["Host: state, spawner, config, themes"]
    common["ide-ui-common: AppKit shorthands, styles, workspace_host"] --> view
    app -->|"a view in a pane"| view["TerminalView, main thread"]
    appkit["AppKit: keys, input methods, mouse, pasteboard, drops"] -->|"guarded: input, keys, mouse, clip"| view
    view -->|"Session::spawn with host().spawner()"| session["ide-terminal Session"]
    view -->|"bytes: keys, mouse reports, pastes past paste_guard"| session
    session -->|"listener(Event) on the reader thread, main_soon"| view
    session -->|"files and pictures a program names"| loader["ViewLoader: this Mac only, sandboxed decoder"]
    view -->|"visible: Renderer and its sink; else drawRect with render::draw"| render["ide-ui-terminal-render"]
    session -->|"render_to_when_ready: a frame waits"| render
    view -->|"input field: complete_later, next_later"| suggest["ide-suggest pool"]
    suggest -->|"main_soon"| view
    view -->|"changed(view, Change), opened(window id, Opened)"| host
    host --> app
```

