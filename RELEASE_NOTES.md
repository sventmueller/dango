## Editor
- The Command Palette (⇧⌘P) lists every command of the menu bar with its shortcut and menu path, and runs it as the menu does.
- “Expand Selection” (⌃⇧⌘→) and “Shrink Selection” (⌃⇧⌘←) grow the selection to the code around it, step by step. Folding, the outline, the breadcrumbs and Sticky Scroll now also work without a language server for Rust, Go, TypeScript, JavaScript, Python and JSON.
- With several carets, an accent typed with a dead key or chosen from the menu of a held key goes in at every caret, and a caret added above or below lands where the arrow key would, also beside emoji and on wrapped lines.
- Files of 20 MB and more, and files with a line longer than 10,000 characters such as minified bundles, open read-only without colours, folding and language server, with a notice above the text.
- Typing in very large files is faster: in a file of 10 MB every key shows within about 11 ms.
- TypeScript and JavaScript show inlay hints for parameter names and types.
- Go build tags set as `goBuildTags` in the project’s `.dango/settings.json` reach gopls, so files with build constraints get their errors and completions.

## Changes from outside
- A git checkout or an agent that changes many files at once no longer holds up the app.
- Open files in folders the file list never expanded follow a change on disk at once, not only when Dango comes to the front.
- An editor without unsaved changes keeps its caret, the line at the top of the screen and its undo when an agent rewrites its file.
- A rename across several files goes back in all of them with one ⌘Z, also in files no editor shows, as long as none of them changed since.

## Toolbar
- The branch button has a fixed width, so switching branches no longer makes the toolbar stutter; long branch names are cut short.
