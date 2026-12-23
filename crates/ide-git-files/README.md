# ide-git-files

git's own files read without running git (E16): a folder's repository through `.git` files and `commondir`, its `HEAD`, `packed-refs` and configuration. Every read is bounded and refuses what is no regular file, since a project folder may hold anything in their place. Running git is `ide-git`. Shared with Tapa (E204).

```mermaid
flowchart LR
    folder["a folder"] --> found["Found: root, git folder, common folder"]
    found --> head["Head"]
    found --> refs["packed_refs"]
    found --> config["config::entries"]
    users["ide-git, ide-project, ide-suggest, ide-ui-terminal"] --> folder
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
