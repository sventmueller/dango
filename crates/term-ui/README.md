# term-ui

Copied from Dango at commit `01bba21a061a1ee15e24336c2bc9b3bd644b6d6c`: ide-ui-terminal (view, input, mouse, links, clipboard) (E2); its copy of Dango's AppKit shorthands (`kit`) and of the window seam (`workspace_host`) went back into ide-ui-common in phase 15 stage 2 (d), on which this crate now builds, so the direction is ide-ui-common ← term-ui (Dango's docs/phase-15.md). `environment_for` gives an agent in a remote workspace the login shell's environment with the stand-ins of the remote programs. P7 brings later changes of either side over; until then this copy is the one that changes here.

```mermaid
flowchart TB
    app["the app: tabs, panes, sidebar"] -->|"install(Host), WorkspaceHost"| host["Host: state, spawner, config, themes"]
    common["ide-ui-common: AppKit shorthands, styles, workspace_host"] --> view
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

