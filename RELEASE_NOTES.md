## Editor
- Very large files open with far less memory: a file of 100 MB now takes about 300 MB instead of more than 540 MB.
- Files with more than about 600,000 lines show all their lines; until now the editor stayed blank further down and a jump to the end showed nothing.
- Typing in a long file with a language server no longer stutters: the editor colours the screen again only when the server's diagnostics actually change, not after every keystroke.
- Each keystroke costs less, also with many diagnostics at the ends of lines.
- In a Python file, folding works right after opening, by indentation until the file's structure is read.

## Agents
- Stopping a Claude session that is not working on anything no longer reports an error.
