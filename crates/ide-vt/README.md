# ide-vt

The terminal's own VT core (E4), which `ide-terminal` keeps each session's screen with: the parser, the screens, and the second look at the output for shell integration marks (OSC 133), the working directory (OSC 7) and local web servers. The terminal of both apps (phase 15, E204), moved here from Tapa with its history; the decision numbers in this README are Tapa's plan's.

```mermaid
flowchart TB
    session["ide-terminal reader thread"] -->|"Terminal::advance(bytes)"| parser["parser: DEC ANSI state machine, ASCII runs through memchr"]
    session -->|"Scanner::feed, the same bytes"| scan["scan: OSC 133, OSC 7, OSC 633 P, dev server URLs"]
    scan -->|"take_events: Mark"| session
    parser -->|"print, execute, CSI, OSC, DCS"| term["term: cursor, modes, styles, tabs, the alternate screen"]
    term --> grid[("Grid: the screen's rows")]
    grid -->|"rows scrolled off the top"| history[("history in pages")]
    term -->|"kitty, sixel, iTerm2, Ratty, Glyph Protocol"| graphics[("images, placements, models, glyphs")]
    graphics -->|"models, glyphs, their protocols' fields"| shapes["ide-vt-shapes"]
    term -->|"reads and decodes through the owner's Loader, or LoadRequest when deferred"| loader["the owner's graphics Loader"]
    term -->|"take_events: Reply, Title, Bell, Clipboard, Notification"| session
    owner["the view, through the session's lock"] -->|"Terminal::resize, selection, search over global lines"| grid
    owner --> history
```

