## Server
- The server now keeps the agent and terminal tabs of the workspaces it runs. A tab opened on the Mac or the iPhone is the same tab everywhere, also for workspaces on remote servers, and a tab in a folder you have not trusted yet shows locked until you trust it.
- The Mac and the iPhone stay with the server through network changes, restarts and reconnects: a prompt goes out once, no update is lost, and where it stays unclear whether a message arrived, the app says so instead of sending it again.

## iPhone
- The iPhone reads the tabs from the server, so a thread opened on the Mac appears at once.

## Under the hood
- The app calls the system through checked interfaces in more places, and CloudKit and Accessibility through reviewed bindings.

## Agents
- Checked against Claude Code 2.1.352, Codex 0.179.0 and OpenCode 2.6.3.
