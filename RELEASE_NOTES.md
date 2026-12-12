## Linux server
- A Linux server now offers the iPhone everything a Mac does, also while your Mac is off: Git status, diffs, commit and push, browsing, previewing, creating and saving files, CI runs with their logs, restart and fix, every agent installed on the host instead of three fixed ones, and the Software Factory.
- The iPhone tells you when an agent on a Linux server is done, an order waits for you or a pipeline failed, and asks you for an agent's permissions there.
- Git, CI and the Software Factory on a Linux server use the host's own credentials (gh, glab or environment variables); nothing is taken from your Mac.
- The Software Factory on a Linux server runs its gates and agent commands in a bubblewrap sandbox. Without a working bubblewrap it stays off, and the iPhone says why.
- On Linux 6.12 and newer, the sandbox also blocks connections to abstract sockets and signals to processes outside it, and keeps credential files hidden that are created only after the start.

## iPhone
- Workspaces of a Linux server no longer appear twice while your Mac has them open.
