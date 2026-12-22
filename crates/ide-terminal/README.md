# ide-terminal

Terminal sessions without a window: the user's shell in a PTY with its screen kept by `ide-vt`, keys, mouse and paste turned into bytes by `ide-keys`, shell integration for prompts and the working directory, the program in front with coding agents recognised, and what pasting an image does. The view draws snapshots and sends input; events arrive on the session's reader thread. The terminal of both apps (phase 15, E204), moved here from Tapa with its history; the decision numbers in this README are Tapa's plan's.

```mermaid
flowchart TB
    view["terminal view, main thread"] -->|"Session::spawn(Options)"| spawn["spawn"]
    spawn -->|"pty::spawn with the login-shell environment"| pty["PTY"]
    pty --> shell(["login shell with integration scripts, or a command"])
    spawn -->|"Supervisor::register as Kind::Terminal"| supervisor["Supervisor"]
    spawn -->|"starts"| reader
    view -->|"key, mouse, paste, write: bytes over a channel, poller woken"| reader["thread terminal-reader: one poll loop"]
    reader <-->|"read output, write pending input"| pty
    reader -->|"ide-vt parser"| term[("ide-vt Terminal: grid and history")]
    reader -->|"files and pictures a program names: a lane, with a deadline"| loader["the view's graphics loader"]
    reader -->|"scan: OSC 133, OSC 7, dev server URLs"| events["listener(Event) on the reader thread"]
    events -->|"Redraw, Title, Marks once per read, Exited, ..."| view
    view -->|"Session::snapshot"| term
    view -->|"Session::foreground: process group of the PTY"| front["Foreground: agent, remote, shell, program"]
    supervisor -->|"on_stop: SIGHUP to the shell and the job in front"| shell
    reader -->|"child exited: Event::Exited, Supervisor::forget"| supervisor
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
