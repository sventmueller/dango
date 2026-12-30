# ide-mac-control-app

The one program with macOS's leave to use other apps and to take pictures of their windows (docs/phase-45.md, E655–E662, V13, R272–R277). launchd starts it for the first message, so macOS counts the leave to it and not to the server, whose agents would share it. Before it answers anything it gives up the network, other programs and nearly every file. It answers only the server that launchd leads and that holds the socket of the user's data folder.

```mermaid
flowchart LR
    server["ide-server: link::Program"] -->|"XPC, signature checked on both sides"| service["ide-mac-helper: service"]
    launchd["launchd"] -->|"starts"| run["run"]
    run --> hull["hull: Seatbelt"]
    hull --> service
    service --> desk["desk: rights, looks, stopping"]
    desk --> look["look, ax: elements"]
    desk --> picture["picture: ScreenCaptureKit"]
    desk --> act["act, input: clicks and keys"]
    desk --> panel["panel: who uses what, Anhalten"]
```

`link` is also linked by the server's program, which has the other end of it. The binary `ide-mac-control-trial` (feature `trial`) has a window of its own used the way an agent would; it is started by hand, as it needs both rights and the pointer.
