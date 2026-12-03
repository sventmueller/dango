## Remote workspaces
- Remote Computer… under "+" in the workspaces panel opens a workspace on another machine over SSH, beside your folders. Terminals and AI agents run there; its row shows the account, the folder and the connection, and its context menu offers Reconnect, Detach and Edit Connection…. It comes back connected after a restart.
- The file list, search, Open Quickly and the preview work on a read-only copy of the files that follows the server. Saving, creating, renaming and deleting go to the server.
- Git runs on the server: status, staging, commit, discard, stash and push, with the change marks in the editor.
- Language servers run on this Mac on the copy, without starting anything the project configures. Tests, Prettier, Docker, forwarded ports, CI and checkpoints run on the server once you chose Run on the Server.
- The debugger runs its adapter on the server for Go, Node.js, Python and Rust (Rust needs LLDB there); breakpoints are set and hit in the copy's files.

## Workspaces
- A workspace's dot in the workspaces panel follows its agents at once.
