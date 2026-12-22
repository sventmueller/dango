# ide-mirror

The read-only copy of a remote workspace's files on this Mac and the changes made to them on the server (E207–E211 in docs/phase-16.md, stages 2 and 3): which server and folder the copy is of (`ssh -G` with a deadline and `pwd -P` there, E209), two framed shells over the workspace's connection, one for short and one for long jobs (E208, `channel.rs`), the listing there with `find` or `git ls-files` and the stats of each file (`scripts.rs`, `list.rs`), the choice of what the copy takes (`select.rs`: no `.env*`, nothing ignored, nothing too large, no names this Mac cannot tell apart, the budgets of stage 0), the archive of the changed files unpacked by its own reader that refuses absolute paths, `..`, devices and links pointing outside (`archive.rs`), and the files written read-only with their mode there in an extended attribute (`copy.rs`, `ide_mirror::copy_mark`). Only this crate writes into the copy; `cargo xtask rules` holds the others to it.

A save, a new file or folder, a rename and a delete go to the server first (`mirror/write.rs`, blocking, on the workspace's queue in the app): one script on the short channel per change. A write follows the file's links, refuses with `changed` where the file holds neither the checksum the document read nor the new bytes, writes a temporary file beside it that takes the mode, group and times of the old one and renames it over the file, so an abort at any step leaves the old content or the new one; a write whose answer was lost asks for the checksum there and counts as done where it is the new one. Then the copy takes the change at once from the script's report, without a fetch, and a round looks at the rest.

Git runs on the server once the user let the workspace run programs there (E209, E212, stage 4): the answer is kept for the identity in `copy.json`, and from then on the listing is Git's. `Mirror::git_server` is the `ide_git::Server` of the copy (`mirror/git.rs`): each git command is a job on a channel, the short one for quick reads and the long one for commands without a limit such as a push, in the folder there that a folder of the copy stands for, with its variables exported and its trace2 events after a marker on standard error; a cancel or a deadline ends its process group through the other channel, and a command that may change files starts a round (`Trigger::Git`). Only a push or pull the user chose agent forwarding for runs on a connection of its own that forwards this Mac's ssh agent (`Transport::agent_shell`).

A round runs when something says the files there may have changed (saving, an agent's tool, the end of a terminal command, a Git command, the window coming to the front), never on a timer; it compares inode, ctime and size with the manifest beside the copy (`copy.json`), takes only what changed and deletes only after a complete listing. An empty listing, a mass deletion, a different server or folder and more files than the budget stop the round and ask (`Report`), Git's `index.lock` delays it, and more than 10 000 changed files ask for a rescan.

```mermaid
flowchart TB
    app["the app: Trigger from save, agent tool, OSC 133, git, focus"] -->|"Mirror::sync"| round["thread copy round: Inner::rounds"]
    round -->|"first round: probe, ssh -G, pwd -P"| identity{"same server and folder as copy.json?"}
    identity -->|"no"| asked["Report::IdentityChanged, paused until accept_identity"]
    identity -->|"yes"| list["short channel: find or git ls-files, then stat"]
    list -->|"index.lock"| list
    list -->|"broken or empty list, mass deletion, over budget"| held["Report::Held, the copy stays"]
    list -->|"complete list"| plan["select: rules, ignores, collisions; compare inode, ctime, size"]
    plan -->|"changed files in batches"| fetch["long channel: tar of the files as base64"]
    fetch -->|"archive::members: refuse unsafe paths and links"| write["copy::Round: stage, mark mode, 0444, rename; folders 0555"]
    plan -->|"gone there"| delete["copy::Round::delete"]
    write --> manifest["copy.json"]
    delete --> manifest
    manifest -->|"Report::Synced with the files, rescan above 10 000"| app
    watcher["the app's watcher on the copy"] -->|"Mirror::changed_here"| round
    open["the app opens a file the copy left out"] -->|"Mirror::fetch"| fetch
    save["a save, the file list, an edit of a language server, on the workspace's queue"] -->|"Mirror::write, create, rename, delete"| change["short channel: one script per change, temp file and rename"]
    change -->|"changed there: refused, the copy fetches the file"| save
    change -->|"report with the stat there"| write
    change -->|"Trigger::Save"| round
    git["ide-git through Mirror::git_server, once runs_there"] -->|"a job: cd, export, git, trace after a marker"| change2["short or long channel; cancel kills the process group"]
    change2 -->|"Trigger::Git"| round
```
