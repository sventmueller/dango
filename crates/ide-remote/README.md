# ide-remote

Workspaces on another machine (E25 in Tapa's plan, E217 in docs/phase-16.md), moved here from Tapa with the terminal (phase 15, E204): the target a workspace connects to, one master connection per workspace over the system's OpenSSH that every terminal and agent of the workspace shares (`session.rs`: where the server refuses a further session, up to three more masters open one after the other, each asking to sign in, and no session opens a connection of its own), which folder there the workspace's folder on this Mac stands for (`registry::path_map`), the commands that run there whatever the user's login shell is (`script.rs`, base64 through `/bin/sh`), and the helper that answers ssh's questions about passwords and host keys through the app (`askpass.rs`).

```mermaid
flowchart TB
    app["the app's remote workspace"] -->|"Connection::new(Target, control_path, askpass::environment)"| conn["Connection"]
    conn -->|"open: Supervisor::spawn as Kind::Tool"| master(["ssh -M -N: the master"])
    master -->|"stderr into a tail"| watch["thread remote-connection: wait, ssh -O check"]
    watch -->|"changed(State): Connecting, Connected, Disconnected, Failed"| app
    master -->|"SSH_ASKPASS: the app's executable as helper"| helper(["askpass::helper"])
    helper -->|"the question with the token over a Unix socket"| listener["thread remote-askpass: Listener"]
    listener -->|"asked(Question): keychain or a sheet, then answer"| app
    terminal["terminal of the workspace"] -->|"terminal_program: /bin/sh waits, then the app's executable, stand_in::run_terminal, ssh -t through a socket"| master
    app -->|"stand_in::write: one script per agent program, first in PATH; registry::set"| standin(["stand-in: the app's executable, stand_in::run"])
    agent["agent crate starting its program"] -->|"finds and starts it as the program"| standin
    standin -->|"exec ssh through the socket, the script in base64 through /bin/sh"| master
    master --> remote(["the other machine: shell, agent, transcripts"])
```
