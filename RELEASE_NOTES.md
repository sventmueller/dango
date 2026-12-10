## Settings
- The settings window is laid out like macOS's own: the pages in a sidebar with their symbols, the page's name as the window's title, and each page in sections of rounded boxes with the title of a row on the left, its switch or control on the right and its explanation in grey below. The General page is grouped into windows, font sizes, editor, browser and sync.

## Workspaces and Git
- Git has a symbol of its own in the activity bar, a merge of two branches, with the number of changes in its corner.
- The workspaces list is calmer: each row shows the name over the folder you chose and what waits, without a folder symbol.

## Agents
- Codex approvals stay with you: Codex 0.175 hands the approvals of some OpenAI sessions to its own reviewer agent unless told otherwise, so Dango now always asks for them to come to you.
- A Claude thread continues under another account again with Claude Code 2.1.341, which otherwise refuses to resume a session another account started.
- The account menu shows its first header again, and the accounts go without the agent's sparkle; the headers group them.

## Fixes
- Switching workspaces could leave the window no longer drawing and refusing every alert, the quit confirmation included, when AppKit raised an error while regrouping the tabs. The switch now always finishes and the window gets its tabbing back.
- Every dependency is updated to its newest release.
