# term-vt

Copied from Dango at commit `01bba21a061a1ee15e24336c2bc9b3bd644b6d6c`: ide-terminal/src/scan.rs and devserver.rs (E2). P7 brings later changes of either side over; until then this copy is the one that changes here.

```mermaid
flowchart TB
    session["term-session reader thread"] -->|"Terminal::advance(bytes)"| parser["parser: DEC ANSI state machine, ASCII runs through memchr"]
    session -->|"Scanner::feed, the same bytes"| scan["scan: OSC 133, OSC 7, OSC 633 P, dev server URLs"]
    scan -->|"take_events: Mark"| session
    parser -->|"print, execute, CSI, OSC, DCS"| term["term: cursor, modes, styles, tabs, the alternate screen"]
    term --> grid[("Grid: the screen's rows")]
    grid -->|"rows scrolled off the top"| history[("history in pages")]
    term -->|"kitty, sixel, iTerm2, Ratty, Glyph Protocol"| graphics[("images, placements, models, glyphs")]
    term -->|"reads and decodes through the owner's Loader, or LoadRequest when deferred"| loader["the owner's graphics Loader"]
    term -->|"take_events: Reply, Title, Bell, Clipboard, Notification"| session
    owner["the view, through the session's lock"] -->|"Terminal::resize, selection, search over global lines"| grid
    owner --> history
```

