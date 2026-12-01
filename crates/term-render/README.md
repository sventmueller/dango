# term-render

Copied from Dango at commit `01bba21a061a1ee15e24336c2bc9b3bd644b6d6c`: ide-ui-terminal (render, gpu, sprites, boxdraw, palette) (E2). P7 brings later changes of either side over; until then this copy is the one that changes here.

```mermaid
flowchart TB
    view["terminal view, main thread"] -->|"Renderer::new(CAMetalLayer), attach(view)"| renderer["Renderer: one surface"]
    view -->|"set_source, set_theme, set_face, set_geometry, set_overlay, set_visible"| renderer
    renderer -->|"inputs under a lock, wake"| thread["render thread with its own run loop"]
    link["CADisplayLink of the view, at its display's rate"] -->|"termRenderTick:"| thread
    thread -->|"nothing new for a few display frames: pause"| link
    reader["session's reader thread"] -->|"FrameSink: a frame waits"| thread
    thread -->|"FrameSource::take"| snapshot[("term-session Snapshot")]
    thread -->|"lines: an unchanged line gives its quads again"| render["render: backgrounds, selection, text, cursor, composed text"]
    view -->|"drawRect without a Metal surface: render::draw"| render
    render -->|"CgCanvas"| cg(["Core Graphics context"])
    render -->|"QuadCanvas: glyphs, line characters, shaped runs drawn once"| sprites[("sprites in atlases shared per face, size and scale")]
    sprites -->|"gpu::Surface::present: one draw call"| layer(["CAMetalLayer drawable"])
```

