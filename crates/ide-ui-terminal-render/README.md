# ide-ui-terminal-render

How a terminal's screen is drawn (E5): the monospaced faces and cells drawn with Core Graphics or as Metal quads over a texture of sprites, line and block characters as shapes, and the colours of both appearances; the Metal path draws on a render thread per display (`thread.rs`, R18). The terminal of both apps (phase 15, E204), moved here from Tapa with its history; the decision numbers in this README are Tapa's plan's.

```mermaid
flowchart TB
    view["terminal view, main thread"] -->|"Renderer::new(CAMetalLayer), attach(view)"| renderer["Renderer: one surface"]
    view -->|"set_source, set_theme, set_face, set_geometry, set_overlay, set_visible"| renderer
    renderer -->|"inputs under a lock, wake"| thread["render thread with its own run loop"]
    link["CADisplayLink of the view, at its display's rate"] -->|"termRenderTick:"| thread
    thread -->|"nothing new for a few display frames: pause"| link
    reader["session's reader thread"] -->|"FrameSink: a frame waits"| thread
    thread -->|"asks for a drawable, never waits for one"| pool["a thread of the system's pool: nextDrawable"]
    pool -->|"the drawable, or none within a second"| thread
    thread -->|"FrameSource::take"| snapshot[("ide-terminal Snapshot")]
    thread -->|"lines: an unchanged line gives its quads again"| render["render: backgrounds, selection, text, cursor, composed text"]
    view -->|"drawRect without a Metal surface: render::draw"| render
    render -->|"CgCanvas"| cg(["Core Graphics context"])
    render -->|"QuadCanvas: glyphs, line characters, shaped runs drawn once"| sprites[("sprites in atlases shared per face, size and scale")]
    sprites -->|"gpu::Surface::present: one draw call"| layer(["CAMetalLayer drawable"])
```

