## Editor
- Shift-Tab outdents the lines it touches by one level, keeps a selection of whole lines and is a single undo step, like Tab; blank lines in a selection stay as they are, so Shift-Tab undoes Tab.
- Enter indents after the words that open a block, and the words that close one go back to the depth of its start; in Python the line after `return`, `pass`, `raise`, `break` or `continue` goes back one level.
- CSS, SCSS and Less are coloured in full: selectors, properties, values, units and at-rules such as `@font-face`. Lua takes its colours from its language server where no lexer colours it.
- Formatting with a language server or the project’s Prettier keeps the cursor and selection on the characters it does not change and keeps the line break at the end of the file; “Format Document” and “Rename” are only offered where a server or Prettier can do them.
- A file opens with the cursor at its start; a Latin-1 file says why it opens read-only; the bar for a file changed or deleted outside Dango keeps its buttons at the right edge.
- Typing at several cursors undoes as typing at one does, a double space in code no longer turns into a full stop, and ⌥⇧F formats the document instead of typing “Ï”.
- Blame at the end of the line shows as soon as the cursor gets there, not only once the line is edited, and in restricted mode the syntax colours show at once.
- The Markdown preview shows the whole document after “Go to Definition”, not only its heading.

## Language servers
- Hover texts show code, headings, emphasis and HTML characters as such, without backticks, asterisks or `&lt;`; a click on the word under an open hover places the cursor, and a hover goes away when undo changes its text.
- The error message shows when the pointer rests on the problem, not only when you jump to it.
- Signature help opens after a completion leaves the cursor inside a call, follows the cursor when an inlay hint before it changes width, shows its documentation as rich text, keeps up when you type faster than the server answers, and works in Java.
- Completion lists close when the cursor moves elsewhere, and a file with two servers, such as CSS with Emmet, lists the second server’s entries when the first has none. Lua completions insert their parentheses and placeholders, and Lua shows inlay hints.
- Quick fixes leave out the refactorings the server disables; the CSS server’s fixes apply; renaming with gopls and clangd reaches files no editor has open, also the second time.
- “Open Quickly” finds symbols with `#` while an editor’s server runs, goes to `file:line`, finds the files Git tracks although an ignore rule covers them, and opens a chosen symbol with its name selected; “Back” after “Go to Definition” into a newly opened file takes one step.
- The status bar offers to install the missing main server of HTML and CSS rather than a second one.

## Run, test and debug
- Test output from go test and nextest reads as text, and “Output of the Test Run” opens at its start; a test the user stops no longer counts as failed.
- “Find Tests” with nextest lists the tests; a folder without a test tool, or one whose tool cannot list (Python without pytest), says why instead of showing an empty panel; after listing alone the panel says “No Tests Run Yet”.
- “Debug Test” builds the Rust test program of the test’s own package and stops a failing Python test once, not again in pytest’s exit.
- The debugger stops at a Rust panic with current toolchains, shows the output of Go programs, keeps adapter messages apart from program output, and stays responsive with 200,000 lines of output.
- Two variables of the same name each show in their own row; a missing debug adapter names the language; a changed `launch.json` shows in the menu at once, and the chosen configuration shows in its menu.
- The test icon in the gutter is no longer cut off, and a click on it runs the test instead of setting a breakpoint.

## Agents
- The agent panel says “No Sessions Yet” with a way to start one while a folder has none.
- After rewinding, a single file is told as “1 file restored”, a conversation shows once under “Continue”, an OpenCode error shows once, and a rewound Codex or OpenCode tab comes back after a restart with its own agent.
- A resumed Claude session keeps each entry’s own time; a renamed Claude session and an archived but open AI tab come back after restarts; a failed Claude start shows its error once.
- The AI input field takes the editor’s current selection after a tab switch, and an OpenCode error no longer offers to sign in to Claude.
- In a Claude tab, /mcp opens the MCP overlay and a bare /config opens the settings; long names in the agent overlays wrap instead of being cut short.

## Software Factory
- The station strip of a work order stands as wide as its stations, counts “Acceptance” as reached once accepted, and its “9 min ago” keeps counting while no work order runs.
- The “New Work Order” form fits the window without widening it, shows what is still missing in grey until you enter something, and its empty “Check command” field keeps what you type.
- The ranking’s buttons are only enabled where they do something, and the set-up’s confirm button only looks primary once it does something.

## Files, tabs and windows
- The Files panel says “Folder Not Found” when the open folder is renamed or deleted and lists it again once it is back; a folder without read access says so; a double-click keeps a file in its own tab.
- Clicks on the tab bar reach the tab under the pointer after a restart with restored workspaces or a file opened into a workspace in the background, and tabs keep their icons; a background tab shows unsaved changes.
- A new tab from “+” opens where the window stands now; “Merge All Windows” merges every window with its content; ⌘W closes the settings and the ACP registry window.
- Workspaces restored at launch keep their tab order and bring back image, PDF and drawing tabs; the trust question of a workspace in the background waits until it comes forward.
- Replace in the project reaches files whose restored tab was not shown yet, and the command palette opens in front of the sidebar and the inspector in the current tab.

## Terminal and Git
- The collapsed block’s “⋯ 3 lines hidden” expands on a click, and the bar of a command block no longer covers the command.
- After a refused branch switch the Git panel shows the current branch; undoing an AI-written commit message also removes its note.

## Settings
- Prices and budgets show with the decimal comma where your locale writes one; the open settings window shows changes made on another Mac, in the menus or in the sidebar at once.
- “Claude’s Stored Rules” shows its “Applies To” column in full.

## App
- Opening Dango again right after quitting it starts it, instead of showing a window that disappears at once; quitting no longer reports the end of a remote workspace’s connection, and the dialog for unsaved changes names a single file and says “Save”.
- After trusting a folder, the status bar no longer says that suggestions only run in trusted folders.
- The remote connection dialog says that Git, tests, containers and the debugger run on the server once you allow it, and the Containers panel keeps a container’s age up to date.
- English texts write “…” without a space before it, as macOS does, and right-to-left languages point the file tree’s and the search’s arrows the right way.
- JSON is read with serde_json 1.0.157, which fixes two published vulnerabilities in parsing untrusted input.
