# ide-suggest

Command suggestions without network (E8), in two stages.

The instant stage answers every key within 2 ms (PLAN section 3; `tests/latency.rs`, checked with `cargo test --release -p ide-suggest --test latency`). It runs on the main thread, so it reads nothing from the disk (`tests/instant.rs`). It draws on four sources:

- the history: every command the sessions ran, with folder, branch, the command before and the exit code, in SQLite at `history.sqlite` in the data folder (A5) and in memory, ranked by frequency and recency, weighed up in the same folder, branch and after the same command; the newest 50,000 stay in memory and in the file, which the disk lane reads at start and writes after each command, and the runs are kept by line, so a key weighs the lines starting with what was typed rather than every run;
- the subcommands, options and values of the Fig completion specs (F93), for specs already parsed;
- file and folder names where a spec's argument takes them, as the delayed stage last listed the folder;
- `next_command`, what followed the previous command (F210).

The colours tell a command the shell cannot run from one it can (`Runnable`) by the names the shell reported, at most 65,536 names or 1 MiB, and by the programs in its `PATH` folders, which the pool lists and lists again once a folder's modification time changed.

The delayed stage runs in a pool of two threads with a 500 ms limit, a cache of a few seconds and a generation counter per asker; stale or late answers are dropped. It does three things:

- It parses specs the instant stage did not have yet, and lists the folders whose names it needs, again only where a folder changed.
- It asks the dynamic sources, which file reads cover except where only a program knows:
  - git branches and remotes from `.git`;
  - `package.json` scripts, Makefile targets and justfile recipes;
  - Cargo packages and binaries;
  - ssh hosts from `~/.ssh/config` and `known_hosts`;
  - docker and podman containers and images, and kubectl resources, from those programs found in absolute `PATH` folders outside the project (E16), run the way the app installed with `install_programs`, such as its supervisor with the login shell's environment (E10, E23); until an app installs one these sources find nothing.
- It works out the next command without input: a typo fix or a `brew install` from Homebrew's local `executables.txt` after "command not found", and an install when a lockfile is newer than what the last install left.

```mermaid
flowchart TB
    field["input field, main thread"] -->|"each key: History::suggest, complete, highlight"| instant["instant stage: memory only, within 2 ms"]
    instant --> history[("History in memory: the newest 50,000, ranked by Context")]
    instant --> specs[("parsed Fig specs; specs/fig.specs mapped into memory")]
    instant --> folders[("folders and PATH programs the pool listed")]
    field -->|"warm_spec on the first word"| warm["thread suggest-spec"]
    warm -->|"spec::load"| specs
    field -->|"complete_later, next_later: a generation per asker"| pool["pool threads suggest-0 and suggest-1, 500 ms limit"]
    pool -->|"parse specs, list changed folders"| specs
    pool --> folders
    pool -->|"dynamic sources: files read, docker and kubectl through Programs, cached a few seconds"| sources(["project files, ~/.ssh, PATH programs"])
    pool -->|"done(Completion) or done(Next) on the pool thread, stale or late ones dropped; main_soon"| field
    app["the app after a command finished"] -->|"History::record"| history
    history -->|"disk lane: read at start, write after each command"| sqlite[("history.sqlite in the data folder")]
```

## Fig specs

`specs/fig.specs` holds the static part of [withfig/autocomplete](https://github.com/withfig/autocomplete) (MIT, `specs/LICENSE-fig`) at commit `aef52acff84c45edde61ae610cc2c964802b9a38`. It holds an index of the names, sorted so a spec is found by bisecting it, and then each spec's JSON packed on its own with LZFSE through Apple's Compression framework (1.6 MB instead of 10.4 MB as lines of JSON), so a lookup unpacks only the spec it needs; `src/spec.rs` describes the layout, and `../tapa/xtask/specs` writes it. The bundle step copies it with its license into the app's `Contents/Resources`, once for both architectures, and the app hands its path to `use_specs` at start; the file is mapped into memory, so a lookup reads only the pages it touches, and the 64 specs used last stay parsed. Without a path, as in tests and a program outside the bundle, the crate's own file is read. Nothing is fetched at runtime.

The file is converted by hand, not in the build (R17):

```sh
git clone --depth 1 https://github.com/withfig/autocomplete /tmp/fig
cargo run --release --manifest-path xtask/specs/Cargo.toml -- /tmp/fig
```

The converter in `xtask/specs` parses the TypeScript with oxc and evaluates only literals, top-level constants and relative imports; nothing of the checkout runs. Functions and generators drop out, and a generator's name or script is kept under `dynamic` for the dynamic sources to recognise (R10). Three things are left out:

- the per-service sub-specs of aws, gcloud and az, 67 of 78 MB;
- hidden entries;
- descriptions beyond their first sentence, at most 100 characters.
