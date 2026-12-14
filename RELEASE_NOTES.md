## Editor
- Prettier only changes your text when it read the whole file and answered completely; otherwise the text stays as it was and Dango says why. Formatting is worked out in the background and applied as one undo step, and anything you typed in the meantime is never overwritten.
- Formatting a large file and undoing a rename across files hold much less memory: formatting a 6 MB file needs about a third less at its peak.
- Diagnostics, semantic colours and the outline keep up with typing at the start of a large file, without moving every mark one by one.
- Replace in Project and language-server edits across files look up their files off the main thread and check again before applying that every file is unchanged and its folder still trusted, so typing stays possible and unsaved changes are kept.

## Agents and terminals
- While an agent streams, a terminal prints and diagnostics arrive, your typing and clicks go first; the background updates wait at most a few frames and keep moving.
- Closed editors, AI tabs and terminals free their memory at once, and agent timelines and terminal copy mode no longer keep a second copy of what they show.

## Docker, Git and Prettier
- Output that is cut short or larger than its limit counts as an error instead of a partial success, and a program that keeps its output open is stopped at its deadline.

## Settings
- A changed setting takes effect once it is saved; if saving fails, the previous value stays everywhere.

## Dango Server
- Messages between Dango and the server and terminal output are limited by size as well as by count, so a slow connection cannot fill the memory, and stopping a session always gets through.
- For every kind of request it is decided explicitly whether it may come over the network.

## iPhone
- Permission requests of Claude sessions can be answered from the iPhone with every option the card offers, such as allowing a command for the whole session, also before the agent has named its session.
