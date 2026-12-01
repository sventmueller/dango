# term-remote

Tapa's own, not copied from Dango. Workspaces on another machine (E25): the target a workspace connects to, one master connection per workspace over the system's OpenSSH that every terminal and agent of the workspace shares, the commands that run there whatever the user's login shell is (`script.rs`, base64 through `/bin/sh`), and the helper that answers ssh's questions about passwords and host keys through the app (`askpass.rs`).

```mermaid
flowchart TB
    app["the app's remote workspace"] -->|"Connection::new(Target, control_path, askpass::environment)"| conn["Connection"]
    conn -->|"open: Supervisor::spawn as Kind::Tool"| master(["ssh -M -N: the master"])
    master -->|"stderr into a tail"| watch["thread remote-connection: wait, ssh -O check"]
    watch -->|"changed(State): Connecting, Connected, Disconnected, Failed"| app
    master -->|"SSH_ASKPASS: the app's executable as helper"| helper(["askpass::helper"])
    helper -->|"the question with the token over a Unix socket"| listener["thread remote-askpass: Listener"]
    listener -->|"asked(Question): keychain or a sheet, then answer"| app
    terminal["terminal of the workspace"] -->|"terminal_program: /bin/sh waits, then ssh -t through the socket"| master
    app -->|"stand_in::write: one script per agent program, first in PATH; registry::set"| standin(["stand-in: the app's executable, stand_in::run"])
    agent["agent crate starting its program"] -->|"finds and starts it as the program"| standin
    standin -->|"exec ssh through the socket, the script in base64 through /bin/sh"| master
    master --> remote(["the other machine: shell, agent, transcripts"])
```
