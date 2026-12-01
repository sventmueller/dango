# term-remote

Tapa's own, not copied from Dango. Workspaces on another machine (E25): the target a workspace connects to, one master connection per workspace over the system's OpenSSH that every terminal and agent of the workspace shares, the commands that run there whatever the user's login shell is (`script.rs`, base64 through `/bin/sh`), and the helper that answers ssh's questions about passwords and host keys through the app (`askpass.rs`).
