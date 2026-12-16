## Workspaces on servers
- Each workspace now lives on exactly one server, your Mac's own or a Linux host, and every client shows that server's list: connect the Mac app or the iPhone app to a server and its workspaces are there, without adding them again.
- The Mac app and the iPhone app both create and remove workspaces on a server. Removing one never deletes its folder; if terminals or agents still run in it, Dango names them and asks before it stops them.
- Adding a server and creating a workspace are separate steps now, so a server can start out empty. On the iPhone, a new workspace picks a folder in the server's home folder, can create a new one, and asks for Face ID or your code before it trusts it.
- On Linux, `ide-server workspace list|add|remove|rename|trust` does the same from the command line.
- Existing workspaces, trusted folders and window layouts carry over on the first start.
- In the sidebar, a remote workspace shows its address as `ssh://account:folder` in place of the connection switch, orange while disconnected and red when the connection failed; Reconnect, Disconnect and Edit Connection are in its context menu.

## iPhone
- PDFs, pictures, Office documents and other files the iPhone previews open again for workspaces on a server the iPhone reaches directly; they came only through iCloud before, which a Linux server does not use.

## Agents
- After every turn of Dango's own agent, the AI tab shows "N files changed · Review": keep or discard each change, undo a discard, and edit a part in place with a double-click.
- Dango's agent can no longer write into `.git` or read stored credentials, not even with every approval granted, and it refuses commands that would delete your home folder, the project or the disk.
- A shell command of Dango's agent can ask for network access or extra writable folders for that one command; you allow it once, for the thread, or not at all.
- Dango's agent edits more reliably: several replacements in one step, tolerant matching of indentation, and a clear error when the file changed since it read it. It also finds definitions and references, renames symbols and applies code actions through the language servers.
- Checked against Claude Code 2.1.348 and Codex 0.178.0.

## Editor
- The gutter shows staged and unstaged changes in two shades, and its popover stages, unstages or restores a change.
- A new Problems panel collects the diagnostics of the language servers and the errors found in terminal output, per file, filterable by severity and source.
- Occurrences of the symbol under the cursor are highlighted, reads and writes in two shades, and code lenses appear above definitions.
- Renaming a file in the file tree updates the imports that refer to it, where the language server supports it.
- Copy a link to the current line or to a commit for GitHub, GitLab, Bitbucket, Gitea, Forgejo, Codeberg, Azure DevOps and sourcehut.
- Vim mode knows functions, classes, comments and indentation as text objects.
- Custom tasks with variables from `tasks.json` in the project or for all projects, with Run Task and Rerun Last Task; `.vscode/tasks.json` can be imported.
- The debugger changes variables while paused and completes input in its console, where the adapter supports it.

## Git
- Push, pull and fetch ask for a password or passphrase in a sheet when Git needs one, and can keep an HTTPS password in the keychain.
- When fewer than 500 files changed, Git reads the status of only those files, which keeps large repositories responsive.

## Projects
- In trusted folders, Dango loads the environment of `direnv` (`.envrc`) and `mise` (`mise.toml`) for terminals, tasks and language servers.
- When no suitable Node is installed, Dango offers to download a verified LTS version for the JavaScript and TypeScript language servers and the debugger.

## Reliability
- Dango notices when it hangs or ended unexpectedly, records it in its log and offers a report on the next start; everything stays on your Mac.
- Quitting no longer waits behind an error message about a workspace that appears while Dango quits.
- Undoing a rename across several files right after it also reverts the files that are not open.
- The terminal no longer stops drawing when several windows ask for their font at the same moment.
- Renamed commands in your own key bindings carry over automatically.
- After a double-click in the file tree opens a file, the next click is no longer lost: tabs of PDFs, Word documents and archives close again with the first click on their close button.
