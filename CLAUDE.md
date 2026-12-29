# CLAUDE.md

Dango, a native macOS editor for working with coding agents. Rust 2024 on AppKit via objc2, no Swift, no Electron; WebKit only in the browser tab and the hidden diagram renderer.

**The plan is binding:** [docs/plan.md](docs/plan.md) (German) holds the decisions (E…), ideas (I…), risks (R…) and the phase order, `docs/phase-*.md` the later ones. The owner refers to them by ID; look an ID up with `rg`. Change architecture only after checking the plan; deviations are reported, not slipped in.

## Commands
`make help` lists the targets, [docs/development.md](docs/development.md) explains them and the self-test. `cargo xtask run` builds and opens the debug app; `make build` signs a release bundle, so it is no compile check.

## Code navigation
Use the code tools of Dango's MCP server (`mcp__dango__*`) where the question is about a symbol: `definition`, `references`, `implementations`, `callers`, `hover`, `symbols`, `outline`, and always `references` before renaming or changing the signature of something used across crates. Use `rg` for text, such as translation keys, plan IDs, comments and docs, and `ast-grep` for code shapes. The language server starts with the first call and needs some minutes to index; until then the tools answer with errors such as "still starting or indexing" or "did not answer in time", so try again later instead of taking them for broken. They do not see code behind a disabled feature (`selftest`) or another target (`ide-companion-ios`), so check those with `rg`. Their diagnostics do not replace the clippy run below. If Dango's tools are missing or fail, go on with `rg`.

## Testing
Tests run once, in the main session, after the last edit. The owner set these tiers; more testing is not better here.
- **Subagents run no tests:** no `cargo test`, `make check`, `make lint`, self-tests, coverage or fuzzing. They compile and lint only the crates they touched (`cargo fmt`, `cargo clippy -p ide-<name> --all-targets -- -D warnings`, with `--features ide-<name>/selftest` after touching self-test code; for `ide-companion-ios` `cargo xtask companion --check`, since the Mac compiles almost none of it), write the tests their task needs and hand back an uncommitted diff; the main session integrates and tests.
- **While working** (main session): at most `cargo test -p ide-<name>` of the touched crates, no full runs between edits.
- **Done:** `cargo test -p ide-<name>` of the touched crates once after the last edit, never `make check`; after a failure re-run only what failed. `make check` runs only in `/ci` or when the owner asks for it (owner's decision 2026-12-13), with `ALL=1` only when the owner asks. UI changes add `cargo xtask selftest probe` and at most the one scenario of the area; look at its window pictures in `target/selftest/*.png` instead of screenshotting the user's screen.
- **Full self-tests** run only in `/ci` (`make ci`; run again it does only what failed or changed), when the owner asks; `make coverage`, `make perf` and `make fuzz` are no part of it and run only when the owner asks for them; `/deploy` needs no seal and pushes main with a green one when there is one.

## Layout
- `crates/ide-*`: everything without a window; no network in default tests.
- `crates/ide-ui-*`: AppKit parts split off the app (E99). They reach app state through their `Host`, workspaces by id through the shared `ide_ui_common::workspace_host` and Dango's panels and inspector through `ide_ui_common::workbench` (`src/host.rs` implements them, `src/main.rs` installs them), never the `AppContext`.
- `src/`: the AppKit app, package `ide-app`; `xtask/`: bundling, signing, self-test runner and the checks of `make lint`.
- Self-test hooks of a production file live in its child module `selftest_probe` (`foo.rs` → `foo/selftest_probe.rs`); the file carries only the declaration. Scenarios reach them only through the one surface of each crate: the app's `crate::probe` (`src/probe.rs`), a UI crate's `probe` module; `cargo xtask rules` refuses a scenario that names a `selftest_probe` module.
- Sibling repos `../splat` and `../lowspeak` are path dependencies (E14); never edit them without an explicit task.
- **Shared with Tapa (E204):** crates marked `[package.metadata.shared]` are also built by `../tapa`, which takes them from here by path; they never name the product, and a change to them is done when Tapa still builds (docs/phase-15.md).

## Rules that are easy to get wrong
- **Product name:** only in `crates/ide-product`. The existing bundle id, keychain service and data folders stay neutral; new identifiers such as the iCloud container and the iPhone app carry the name under `app.dango` (E18).
- **Processes:** every child process goes through `ide_process::Supervisor` with the login-shell environment from `src/environment.rs`, never the GUI process's PATH (E10, E23).
- **Trust:** nothing a project folder configures runs before the user trusted it (`project::is_trusted`, in a UI crate its `Host`; E22).
- **Remote copy:** only `ide-mirror` writes into the copy (E207, E210): a remote workspace's folder on this Mac is its read-only copy, which no other code writes, marks or deletes; `cargo xtask rules` refuses writes in `ide-ui-remote` and `src/remote.rs` and `copy_mark::set` outside `ide-mirror`.
- **Texts:** German is the key, `t("…")` / `tf("… {}", &[..])` from `splat_i18n`. Every new key needs an entry in `resources/en.lproj/Localizable.strings` (`tests/translations.rs`); the other 33 languages follow [docs/glossary.md](docs/glossary.md) (E15; 7,000 lines, search it, do not read it).
- **State:** no new `thread_local!` or state in statics; open objects, running work and app state live in `AppContext` (`src/context.rs`), and answers from worker threads carry ids, not objects (E97). Exceptions are listed in [xtask/thread-locals.md](xtask/thread-locals.md). Hand the context or a window id along instead of calling `window::shell::app()`/`try_app()` (E143): `cargo xtask rules` holds their number under a ceiling. All its ceilings are in [xtask/ceilings.toml](xtask/ceilings.toml): more fails and names the files that grew, fewer passes, so never edit a limit after removing something; raising one needs a `raised = "why"`.
- **Shape (E98):** no Rust file over 1000 lines; models of panels and tabs know no AppKit. Clippy caps functions at 100 lines; split them instead of allowing the lint.
- **AppKit callbacks** run inside `guarded(..)`; main-thread hops via `main_soon`. Every `unsafe` block has a `// SAFETY:` comment (clippy denies it otherwise).
- **TextKit:** the editor is TextKit 2; calling `layoutManager()` on it switches it to TextKit 1 for good (E7).
- **Dependencies:** after adding, removing or changing a dependency or a crate, run `cargo hakari generate` and `cargo hakari manage-deps` (E194); `make lint` fails otherwise.
- **macOS 27 split views** have more subviews than items: read sizes from the split view item's view controller, not from `splitView().subviews()`.
- Commits, pushes and anything outward-facing only when the owner asks.
