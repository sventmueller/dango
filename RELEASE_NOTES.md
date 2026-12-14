## Editor
- Text typed while a file is being saved can no longer be lost after a crash: the recovery copy is only removed once the document is really saved, and an older copy job can neither delete a newer copy nor bring back a removed one.
- Saving always comes to an end: when the disk is busy or unavailable, Dango retries for a limited time without freezing, then tells you why and keeps your unsaved changes in the editor instead of hanging or reporting success.
- Opening and saving files take precedence over previews and background upkeep, so a slow Markdown preview or a busy folder no longer holds up ⌘S; settings and window layouts are no longer written on the main thread when the disk is busy.
- Go to definition, find uses and the symbol list prepare their results off the main thread, look up each line directly instead of rereading the file, and ignore answers that arrive after you typed or switched tabs.
- Inline predictions take only the changed part of the document when you accept them, and the secrets check before sending text to an external provider now applies to exactly the text that is sent, even when a file is reopened with different content.

## Agents
- Attaching files to a message no longer reads them on the main thread; large files and line excerpts are read only as far as needed, and attachments keep their order however long each takes.
- API keys are read from the keychain when they are used instead of being kept in memory for the whole session, wiped from memory afterwards and left out of diagnostic output.
- Dango keeps track of the memory its terminals, editors, agent timelines and images hold, and under memory pressure frees data of tabs that have been out of view for a while, without touching history, scrollback, selections or unsaved text.

## Security
- Project trust follows the folder a link points to now: a link that is moved to another folder is checked again, and an unreadable trust file blocks changes instead of being overwritten.

## Dango Server
- Agent requests always get an answer: a failed start, a crash in a request or a lost connection ends the waiting requests with a clear reason, a new worker takes over, and no command runs twice; the queue is limited in size and always keeps room to stop a session.

## iPhone
- A thread counts as working while its background agents run, also after its own answer has ended.
- CI runs and jobs that were skipped, cancelled or ended without a result show as such in grey instead of as successful, and a skipped job says that it has no log instead of claiming the repository does not exist.
- Software Factory drafts can be shown, edited, started and discarded on the iPhone; an open draft tab takes in the iPhone's edits, and the iPhone connects to a restarted server instead of the outdated one.
