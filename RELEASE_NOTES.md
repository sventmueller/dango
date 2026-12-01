## Terminal
- Resizing a window while a terminal is scrolled back in its history no longer crashes Dango.
- A program that sends more than 64 KB to the clipboard no longer leaves a cut-off part of it there; Dango ignores the whole request.
- A rare case in which a terminal briefly showed an older screen after scrolling or resizing is fixed.

## AI tab
- Signing in to Codex, or to an MCP server through Codex, now says whether it worked, and an open dialog shows the new state.

## Git
- Dango reads a repository's `.git` file exactly as Git does, at most 1 MiB of it and never through a link, so a prepared repository can no longer make Dango read gigabytes or a file the link points to.
