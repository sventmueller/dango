## iPhone
- The phone lists the workspaces in the order of the Mac's sidebar and shows every running copy of Dango in a section of its own; a copy that quit leaves the list within three minutes.
- Text files up to 256 KB can be edited on the phone; a save reaches the Mac only while the file is unchanged there and no editor holds it unsaved. Pictures, PDFs, audio, video, fonts and office documents up to 20 MB open in a preview.
- Fixes from testing on the phone: the branch follows a commit or push, a command stopped with Ctrl-C no longer counts as failed, a question notifies only once its answers are there, and the workspace list explains a missing iCloud account or Mac instead of staying blank.
- Voice control answers more briefly: it no longer repeats or confirms what you said and names only the thread a prompt goes to. It answers in the language you speak, otherwise in the app's, and dictation is transcribed in the app's language.

## CI
- The CI state of a workspace on the Mac and the phone counts only the newest run of each workflow, so an older failure that a later run fixed no longer shows as failed.
