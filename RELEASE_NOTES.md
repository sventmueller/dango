## Terminal
- Typing at the prompt no longer waits for the disk: completions, the command history and the colours of commands are prepared in the background, and each character appears in the next frame together with its colours. Keys reach a program even while it floods the terminal with output.
- Programs can no longer freeze the terminal with images, registered glyphs or 3D models: files and pictures load in the background with a time limit, and animations, glyphs and models stay within memory limits.
- Hidden terminals give their graphics memory back, all terminals share one glyph cache at a quarter of its former size, and plain text output is as fast as before 1.0.5 again.
- The command history masks secrets such as tokens and passwords, also in commands kept earlier.
- A program that sends many notifications in a row shows three at once and then one every five seconds; the red dot on its tab stands for the rest.

## AI tab
- A click on a link to a file in an answer opens it in the editor instead of the Finder reporting an error, for paths from the session's folder, absolute paths and file addresses, also with a line number after them. A folder shows in the Finder, and web addresses open as before.
