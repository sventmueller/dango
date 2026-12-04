## Software Factory
- “New Work Order…” opens a draft tab instead of a small sheet. You describe the goal in the same composer as in the AI tab, with Markdown, and can drag in or paste files, pictures and text; the app keeps copies of them with the work order and checks text attachments for secrets before it starts.
- Choose the course yourself: “With Planning” has a planner write the specification first, “Direct” starts building right away.
- With planning, the planner can ask you questions, which you answer in the tab, or split a large goal into two to eight sub-orders. You can merge, drop or comment on them before they are created; a sub-order that depends on another waits until that one has been taken over and then starts on the new state.
- The work order tab shows what is happening now: the turn, the time, the cost and the last tool calls. Questions from the builder show their text with an answer field, permission requests show the command with “Allow” and “Deny”.
- You review the diff in the tab itself: accept or discard each hunk, mark files as viewed, and see the reviewer’s findings next to their hunk.
- The test report comes in two levels: the criteria, the checks passed and the cost first, everything else under “Details”.
- A project without confirmed check commands starts with a setup that detects them, lets you choose what is copied along and runs a trial in a worktree of its own; only a green trial confirms the setup.
- Clearer names: “Test Report”, “Checks”, “Allowed paths” and “Helper”. The empty overview explains the four steps of a work order.

## AI tab
- In Claude tabs, a subagent or shell command that runs longer than 10 seconds moves to the background, so the conversation goes on while it works.
- The link to the background work shows only in Claude tabs, the only ones where it does anything.
- A Codex command that the sandbox refuses now shows as a command card of its own, also when Codex ran it from a script.
- With a Claude subscription, a cleared conversation no longer shows costs in dollars.

## Workspaces
- The welcome tab of a workspace is the project’s start page: its name, path, branch, changed files and CI state, “Get Started” with a new AI thread, terminal, Open Quickly and work order, and “Continue” with the latest agent sessions of the folder.
- The window shows after half a second at launch, also with many workspaces: the workspaces off screen come back right after it.
- The selection in the workspace list stays grey when the list has the keyboard focus.

## Editor
- Inlay hints of rust-analyzer appear as soon as it has loaded the project, without scrolling or typing first.
