# Thread-locals

The `thread_local!` statics the code may keep, with what each holds, how long that lives and why it stays. Open objects, running work and app state live in the app context (`src/context.rs`) instead, which the app delegate creates and hands to the window controllers by `Rc`; an answer from a worker thread carries only ids and the result, and finds its object through the context on the main thread, or nothing once it closed (E97).

The UI crates split off in B19 (E99, `crates/ide-ui-*`) cannot see the app context. Each declares a `Host` trait and an install-once hook (a `OnceLock`, like `splat_i18n::install`); `src/host.rs` implements the traits and `src/main.rs` installs them at launch. A crate reaches its state, an `Rc` the app context owns, and windows by their id only through its `Host`. The hooks are not thread-locals and need no row here.

A thread-local may stay only for one of these reasons:

- **cache**: it holds nothing the app decides on, only what it could make again: colours, fonts, pictures, a setting as last read, or a stateless object that menu items and buttons need alive because they hold their target weakly and that aims at no particular window.
- **once per process**: macOS wants the object exactly once in the app, such as the `WKWebsiteDataStore`.
- **self-test**: the self-test's own record of a run, built only with the `selftest` feature; it is not app state, and `selftest::prepare` records checks before the app delegate exists.

`make lint` runs `cargo xtask thread-locals`, which fails for every `thread_local!` static that this table does not list with a target starting with "stays"; `cargo xtask rules --lower` takes out the rows here and below whose static is gone. A new thread-local therefore needs a row here first, and a reason from the list above.

| File | Static | Holds | Lives | Target |
|---|---|---|---|---|
| `crates/ide-remote-testing/src/lib.rs` | `REMOTES` | the unit tests' remote workspaces | test | stays: self-test (test host) |
| `crates/ide-ui-agent-kit/src/format.rs` | `CENTS` | the formatter of costs below a dollar | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `COMPONENTS` | the formatter of ages without "ago", like `7 Min.` | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `DATE_AND_TIME` | the formatter of times on another day | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `DECIMAL` | the formatter of costs in an agent's own unit | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `DOLLARS` | the formatter of costs from a dollar on | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `PERCENT` | the formatter of shares | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `RELATIVE` | the formatter of ages like `vor 5 Min.` | app | stays: cache |
| `crates/ide-ui-agent-kit/src/format.rs` | `TIME` | the formatter of times of today | app | stays: cache |
| `crates/ide-ui-agent-kit/src/text_size.rs` | `SIZE` | the AI tabs' text size as last read from the settings | app | stays: cache (a setting as last read) |
| `crates/ide-ui-browser/src/web.rs` | `STORE` | the browser tabs' `WKWebsiteDataStore` | app | stays: once per process |
| `crates/ide-ui-common/src/file_outline.rs` | `CHEVRONS` | the folder tree's chevrons by state and size | app | stays: cache |
| `crates/ide-ui-common/src/panel/chevron.rs` | `IMAGES` | the chevrons the panels' outline views draw, by symbol, emphasis, appearance and size | app | stays: cache |
| `crates/ide-ui-common/src/paint.rs` | `CODE` | the colours of code by its kind | app | stays: cache |
| `crates/ide-ui-common/src/ground.rs` | `SHOWN` | how far windows let the desktop through, as last read from the settings | app | stays: cache (a setting as last read) |
| `crates/ide-ui-common/src/paint.rs` | `COLOURS` | the views' colours by what they are for | app | stays: cache |
| `crates/ide-ui-common/src/theme.rs` | `SHOWN` | the theme in use as last read from the settings | app | stays: cache (a setting as last read) |
| `crates/ide-ui-common/src/colour.rs` | `ACCENTS` | accent colours by base colour or depth | app | stays: cache |
| `crates/ide-ui-common/src/style.rs` | `ACCENT` | the terracotta as a dynamic colour | app | stays: cache |
| `crates/ide-ui-common/src/style.rs` | `TOKEN_COLORS` | colours by token kind | app, until the appearance changes | stays: cache |
| `crates/ide-ui-common/src/interface_size.rs` | `SIZE` | the interface's text size as last read from the settings | app | stays: cache (a setting as last read) |
| `crates/ide-ui-companion/src/answering.rs` | `HEARD` | the answers the Mac gave to commands the self-test carried out here | self-test run | stays: self-test |
| `crates/ide-ui-git/src/commands.rs` | `COMMANDS` | action target of the Git menu, without state; acts on the window in front | app (menu items hold their target weakly) | stays: cache (stateless object that aims at no particular window) |
| `crates/ide-ui-icons/src/lib.rs` | `TEMPLATES` | file icons by shape and interface scale | app | stays: cache |
| `crates/ide-ui-icons/src/logo.rs` | `IMAGES` | drawn logos by name | app | stays: cache |
| `crates/ide-ui-icons/src/pack.rs` | `KEPT` | the set of file icons in use, its decoded pictures and the views that show them, weakly | until another set is chosen | stays: cache |
| `crates/ide-ui-lsp/src/inlay.rs` | `CHOSEN` | the inlay hint settings as last chosen | app | stays: cache (of the setting) |
| `crates/ide-ui-lsp/src/languages.rs` | `CUSTOM` | the language servers the user set up, read from the settings | until `servers_changed` | stays: cache (of the setting) |
| `crates/ide-ui-terminal-render/src/atlases.rs` | `ATLASES` | the glyph and image atlases of the render thread | render thread | stays: cache (rebuilt from the fonts and pictures; per thread because only the render thread draws) |
| `crates/ide-ui-terminal-render/src/thread.rs` | `SURFACES` | the Metal surfaces of the terminal views, by view id | render thread, while each view lives | stays: state of the render thread, which an `Rc` context cannot reach |
| `crates/ide-terminal/src/sys.rs` | `ARGUMENTS` | a reused buffer for a process's arguments as the system writes them | the calling thread | stays: cache (a buffer, no state) |
| `crates/ide-suggest/src/disk.rs` | `TOUCHES` | how often the suggestions touched the disk, for the tests | the calling thread | stays: self-test (a count the tests read) |
| `crates/ide-ui-terminal/src/git.rs` | `THIS_TURN` | the branches the main thread read in this turn of its run loop, by folder | one turn of the run loop | stays: cache |
| `crates/ide-ui-terminal/src/secure.rs` | `MANUAL` | the user's choice of Secure Keyboard Entry as last read | app | stays: cache (a setting as last read) |
| `crates/ide-ui-terminal/src/secure.rs` | `ON` | whether Secure Keyboard Entry is on | app | stays: once per process (macOS keeps one such state for the app) |
| `crates/ide-ui-terminal/tests/parts.rs` | `CONFIG` | the default settings of the test's host | test | stays: self-test (test host) |
| `crates/ide-ui-terminal/tests/parts.rs` | `STATE` | the test host's state | test | stays: self-test (test host) |
| `crates/ide-ui-terminal/tests/parts.rs` | `THEMES` | the test host's themes | test | stays: self-test (test host) |
| `crates/ide-ui-editor/tests/support/mod.rs` | `PREVIEWS` | the test host's preview tabs | test | stays: self-test (test host) |
| `crates/ide-ui-editor/tests/support/mod.rs` | `STATE` | the test host's state | test | stays: self-test (test host) |
| `crates/ide-ui-files/tests/panel.rs` | `ANSWERED` | the questions the test has answered | test | stays: self-test (test host) |
| `crates/ide-ui-git/tests/views/stub.rs` | `STATE` | the test host's state | test | stays: self-test (test host) |
| `crates/ide-ui-preview/tests/pictures.rs` | `SELECTED` | the tabs the test host was asked to select | test | stays: self-test (test host) |
| `crates/ide-ui-preview/tests/pictures.rs` | `TABS` | the tabs the test host was asked to add | test | stays: self-test (test host) |
| `crates/ide-ui-remote/src/testing.rs` | `CALLS` | what the unit tests' host was asked | test | stays: self-test (test host) |
| `crates/ide-ui-remote/src/testing.rs` | `REMOTES` | the unit tests' remote workspaces | test | stays: self-test (test host) |
| `crates/ide-ui-remote/src/testing.rs` | `QUITTING` | whether the unit tests' app quits | test | stays: self-test (test host) |
| `crates/ide-ui-remote/src/testing.rs` | `WINDOWS_ASKED` | how often the unit tests' host was asked for a window | test | stays: self-test (test host) |
| `crates/ide-ui-remote/tests/sheets/stub.rs` | `CALLS` | what the test host was asked | test | stays: self-test (test host) |
| `crates/ide-ui-remote/tests/sheets/stub.rs` | `REMOTES` | the test host's remote workspaces | test | stays: self-test (test host) |
| `crates/ide-ui-remote/tests/sheets/stub.rs` | `WINDOW` | the test's window | test | stays: self-test (test host) |
| `crates/ide-ui-workspaces/src/cell.rs` | `FONTS` | the fonts of the sidebar's rows at the interface size they were made for | app | stays: cache |
| `crates/ide-vt/src/history.rs` | `WORK` | how many rows were copied out of a history and how many pages were looked at for them, only in tests | test | stays: self-test (a count the tests read) |
| `crates/ide-vt/src/scan.rs` | `PIECES` | how often the scanner went round its loop, only in tests | test | stays: self-test (a count the tests read) |
| `crates/ide-vt/src/scan.rs` | `SLOW_ONLY` | turns the fast path off so a test compares with the loop alone | test | stays: self-test (a switch the tests set) |
| `crates/ide-vt/src/term/images.rs` | `ABOVE` | how many rows above the view snapshots looked at, only in tests | test | stays: self-test (a count the tests read) |
| `crates/ide-vt/src/term/images.rs` | `SCANS` | how often the grid was looked through for anchors, only in tests | test | stays: self-test (a count the tests read) |
| `crates/ide-ui-editor/src/blame.rs` | `CACHE` | blame results by file and commit | app, the oldest drop out | stays: cache |
| `crates/ide-ui-editor/src/style.rs` | `STYLED_FONTS` | fonts by size and style | app | stays: cache |
| `src/selftest.rs` | `CHECKS` | the self-test's checks | self-test run, from before the app delegate exists (`prepare`) | stays: self-test |
| `src/selftest/a11y.rs` | `LEFT_OUT` | the controls Tab leaves out on purpose | self-test run | stays: self-test (written from every step of the scenario's walk, which chains plain function steps) |
| `src/selftest/a11y.rs` | `REPORTED` | the accessibility findings reported so far | self-test run | stays: self-test (written from every step of the scenario's walk, which chains plain function steps) |
| `src/selftest/git/message.rs` | `STUB` | the stub provider for commit messages | self-test run | stays: self-test (the stub server lives for the whole scenario and many plain function steps read it) |
| `src/updates.rs` | `CONTROLLER` | the Sparkle updater | app | stays: once per process |
| `src/window/new_tab_button.rs` | `MONITOR` | the local event monitor for the "+" of the tab bars | app | stays: once per process |

## Statics

Process-wide statics whose type keeps state that changes (a mutex, a once-cell, an atomic, a lane and the like) in `src/` and every crate in `crates/`. They bypass the app context like a thread-local, so the same rule holds: what the app decides on lives in `AppContext`; a static may stay only for one of these reasons:

- **install-once hook**: a UI crate's `Host`, as described above.
- **once per process**: something the app has exactly once, such as the login shell's environment or the git program, which worker threads read and the main thread's context cannot hand them.
- **worker threads**: a lane of worker threads, or what code on them shares, which an `Rc` context cannot reach.
- **cache**: as above, only what could be made again.
- **serial**: a counter that hands out unique numbers off the main thread and holds nothing else.
- **lock**: a lock that holds nothing and only serializes access to a file, the keychain or another resource outside the process, which every thread shares.

Code built only for tests or the self-test is not listed: what `#[cfg(test)]` or `#[cfg(feature = "selftest")]` marks, on the item or on a `mod` declaration on the way to its file (`src/selftest/`, a file's `selftest_probe.rs`, a test file split off with `#[path]`). `make lint` runs `cargo xtask rules`, which reads the sources as syntax trees and fails for a static whose type keeps state (also behind a `type` alias, or `static mut`) that this table does not list.

| File | Static | Holds | Reason |
|---|---|---|---|

| `crates/ide-core/src/open_files.rs` | `BEFORE` | the limit of open files the process was started with, which terminals give their shells | once per process |
| `crates/ide-secrets/src/lib.rs` | `STORE` | the secrets of a debug build, which has no keychain | once per process |
| `crates/ide-ui-activity/src/host.rs` | `HOST` | the activity view's `Host` | install-once hook |
| `crates/ide-ui-agent/src/host.rs` | `HOST` | the AI tab's `Host` | install-once hook |
| `crates/ide-ui-agent-composer/src/host.rs` | `HOST` | the agent composer's `Host` | install-once hook |
| `crates/ide-ui-agent-model/src/host.rs` | `HOST` | the agent tab model's `Host` | install-once hook |
| `crates/ide-ui-agent-own/src/host.rs` | `HOST` | the own agent's `Host` | install-once hook |
| `crates/ide-ui-companion/src/host.rs` | `HOST` | the companion's `Host` | install-once hook |
| `crates/ide-ui-common/src/notify.rs` | `ASKED` | whether macOS was asked to allow notifications | once per process |
| `crates/ide-ui-common/src/notify.rs` | `NOTIFIED` | how many notifications were posted, which the self-test reads | serial |
| `crates/ide-ui-agent-own/src/lib.rs` | `CACHE` | the models each endpoint offered last | cache |
| `crates/ide-ui-agent-own/src/lib.rs` | `STORE` | the app's store of secrets, handed over from the app context, where the keys are | once per process |
| `crates/ide-ui-browser/src/host.rs` | `HOST` | the browser's `Host` | install-once hook |
| `crates/ide-ui-browser/src/web.rs` | `NAME` | Safari's part of the user agent | cache |
| `crates/ide-ui-ci/src/host.rs` | `HOST` | the CI panel's `Host` | install-once hook |
| `crates/ide-ui-automation/src/host.rs` | `HOST` | the Automation panel's `Host` | install-once hook |
| `crates/ide-ui-containers/src/host.rs` | `HOST` | the Containers panel's `Host` | install-once hook |
| `crates/ide-ui-common/src/util/stall.rs` | `OBSERVER` | the run loop observer that times the main thread | once per process |
| `crates/ide-ui-common/src/util/stall.rs` | `WORST` | the longest main-thread step since the self-test last asked | serial |
| `crates/ide-ui-common/src/text_view.rs` | `NEXT_SERIAL` | the number of the next editor | serial |
| `crates/ide-ui-common/src/workbench.rs` | `HOST` | the `WorkbenchHost` Dango's own crates reach a folder window's panels, inspector and preview tabs through | install-once hook |
| `crates/ide-ui-common/src/workspace_host.rs` | `HOST` | the `WorkspaceHost` the UI crates of both apps reach workspaces through | install-once hook |
| `crates/ide-ui-debug/src/host.rs` | `HOST` | the debugger's `Host` | install-once hook |
| `crates/ide-extensions/src/store/process.rs` | `NEXT` | the number of the next file that says what a process holds | serial |
| `crates/ide-ui-extensions/src/host.rs` | `HOST` | the `Host` of the look and the extensions page | install-once hook |
| `crates/ide-ui-extensions/src/state.rs` | `GALLERY` | the lane that asks the gallery | worker threads |
| `crates/ide-ui-extensions/src/state.rs` | `STORE` | the lane that reads and changes the extension store | worker threads |
| `crates/ide-ui-icons/src/pack.rs` | `PICTURES` | the lane that has file icons decoded | worker threads |
| `crates/ide-ui-lsp/src/host.rs` | `HOST` | the language servers' `Host` | install-once hook |
| `crates/ide-ui-preview/src/host.rs` | `HOST` | the previews' `Host` | install-once hook |
| `crates/ide-ui-remote/src/host.rs` | `HOST` | the remote workspaces' `Host` | install-once hook |
| `crates/ide-ui-settings/src/host.rs` | `HOST` | the settings window's `Host` | install-once hook |
| `crates/ide-ui-terminal-render/src/atlases.rs` | `ALIVE` | how many atlases exist, which the memory check reads | serial |
| `crates/ide-ui-terminal-render/src/atlases.rs` | `MADE` | how many atlases were made | serial |
| `crates/ide-ui-terminal-render/src/gpu.rs` | `PIPELINES` | how many pipelines were compiled | serial |
| `crates/ide-ui-terminal-render/src/gpu.rs` | `SHARED` | the GPU the terminal views draw with | once per process |
| `crates/ide-ui-terminal-render/src/fonts.rs` | `MADE` | the number of the next set of fonts | serial |
| `crates/ide-ui-terminal-render/src/shape_cache.rs` | `STATE` | the keys of the cache's hash | once per process |
| `crates/ide-ui-terminal-render/src/sprites.rs` | `RASTERIZED` | how many glyphs were drawn | serial |
| `crates/ide-ui-terminal-render/src/thread.rs` | `EPOCH` | the moment the frames' times count from | once per process |
| `crates/ide-ui-terminal-render/src/thread.rs` | `FIRST` | whether the first frame was marked | once per process |
| `crates/ide-ui-terminal-render/src/thread.rs` | `NEXT` | the number of the next surface | serial |
| `crates/ide-ui-terminal-render/src/thread.rs` | `PRESENTED` | how many pictures were committed | serial |
| `crates/ide-ui-terminal-render/src/thread.rs` | `STALE` | how many pictures were committed with outdated colours | serial |
| `crates/ide-ui-terminal-render/src/thread.rs` | `THREAD` | the render thread | worker threads |
| `crates/ide-ui-terminal/src/host.rs` | `HOST` | the terminal's `Host` | install-once hook |
| `crates/ide-ui-terminal/src/host.rs` | `LEFT_OPTION_AS_META` | whether the left ⌥ is Meta, a setting the key handling reads; Tapa sets it before its terminal state exists, so it cannot move there | cache |
| `crates/ide-ui-terminal/src/host.rs` | `RIGHT_OPTION_AS_META` | whether the right ⌥ is Meta, a setting the key handling reads; Tapa sets it before its terminal state exists, so it cannot move there | cache |
| `crates/ide-ui-terminal/src/mouse/pointer.rs` | `LINK_OPEN` | the lane that opens links | worker threads |
| `crates/ide-ui-tests/src/host.rs` | `HOST` | the Tests panel's `Host` | install-once hook |
| `crates/ide-ui-dictation/src/hub.rs` | `HOST` | the dictation's `Host` | install-once hook |
| `crates/ide-ui-editor/src/host.rs` | `HOST` | the editor's `Host` | install-once hook |
| `crates/ide-ui-factory/src/host.rs` | `HOST` | the Leitstand's `Host` | install-once hook |
| `crates/ide-ui-files/src/folder.rs` | `FOLDERS` | the thread that reads the folders of the file list | worker threads |
| `crates/ide-ui-files/src/host.rs` | `HOST` | the file list's `Host` | install-once hook |
| `crates/ide-ui-git/src/host.rs` | `HOST` | the Git panel's `Host` | install-once hook |
| `crates/ide-ui-git/src/work.rs` | `GIT` | the git program and its environment | once per process |
| `crates/ide-health/src/app_log.rs` | `WRITER` | the thread that writes the main thread's log lines | worker threads |
| `crates/ide-ui-git/src/work.rs` | `HERE` | the threads of git work in repositories on this Mac | worker threads |
| `crates/ide-ui-git/src/work.rs` | `THERE` | the threads of git work in remote workspaces | worker threads |
| `crates/ide-ui-ci/src/login.rs` | `CALLBACK_PORT` | the login's local callback port while one listens on it | worker threads |
| `crates/ide-ui-ci/src/work.rs` | `AUTH` | the app-wide keeper of CI tokens, which CI work on worker threads and the Leitstand's calls of `client` and `access` share | worker threads |
| `crates/ide-ui-ci/src/work.rs` | `LANE` | the CI panel's worker threads | worker threads |
| `crates/ide-ui-terminal/src/git.rs` | `LANE` | the thread that reads a terminal's git branch | worker threads |
| `crates/ide-ui-ci/src/work.rs` | `NETWORK` | the HTTP transport every CI call on a worker thread goes through | worker threads |
| `crates/ide-ui-ci/src/work.rs` | `STORE` | the app's store of secrets, handed over from the app context at launch, where the tokens are | install-once hook |
| `crates/ide-ui-editor/src/held/recovery.rs` | `COPIES` | the thread that writes copies of unsaved text | worker threads |
| `crates/ide-ui-lsp/src/edits/lane.rs` | `EDITS` | the thread that applies a server's workspace edits | worker threads |
| `src/environment.rs` | `ENVIRONMENT` | the login shell's environment | once per process |
| `src/environment.rs` | `READY` | whether that environment is read, for threads that wait for it | once per process |
| `src/environment.rs` | `PROJECTS` | what direnv and mise add for each project folder, until its files change | cache |
| `src/project.rs` | `FOLDERS` | the threads that open the folders of windows | worker threads |
| `src/trust.rs` | `TRUST` | the threads that ask the disk whether a folder is trusted | worker threads |
| `crates/ide-ui-files/src/panel.rs` | `OPENING` | the threads that open the folders of file lists | worker threads |
| `crates/ide-ui-lsp/src/languages.rs` | `REGISTRY` | the language server registry, built once the environment is known | once per process |
| `crates/ide-agent-core/src/mapping.rs` | `ORIGIN` | the origin of the newest session's entry keys | serial |
| `crates/ide-claude/src/history.rs` | `SUMMARIES` | the session summaries read so far, by folder, with a lock per folder | cache |
| `crates/ide-claude/src/input.rs` | `COUNTER` | the part of a message id that keeps two ids of one moment apart | serial |
| `crates/ide-cloud/src/lib.rs` | `COPIES` | the number of the next copy of a CloudKit asset | serial |
| `crates/ide-companion-ios/src/clock.rs` | `MEASURED` | when the iPhone's clock was last measured against the Mac's | once per process |
| `crates/ide-companion-ios/src/clock.rs` | `NEXT` | the slot of the next measure of the clock | serial |
| `crates/ide-companion-ios/src/clock.rs` | `OFFSET` | the offset of the iPhone's clock in force, read by every thread that stamps a message | once per process |
| `crates/ide-companion-ios/src/clock.rs` | `SAMPLES` | the last measures of the clock's offset | once per process |
| `crates/ide-companion-ios/src/direct/keychain.rs` | `CHANGES` | nothing; held over a whole change of the keychain | lock |
| `crates/ide-companion-ios/src/direct/pool.rs` | `POOL` | the open connections to the paired servers, which network threads share | worker threads |
| `crates/ide-companion-ios/src/direct/route.rs` | `ROUTES` | the paired servers as the direct reads on network threads found them | worker threads |
| `crates/ide-companion-ios/src/link.rs` | `RECENT` | the commands sent last, which requests racing on network threads merge into the presence record | worker threads |
| `crates/ide-companion-ios/src/thread/attach.rs` | `FILES` | the number of the next file of a picked image | serial |
| `crates/ide-core/src/atomic_write.rs` | `NEXT` | the number of the next temporary file | serial |
| `crates/ide-core/src/callback.rs` | `INSTALLED` | the record of the main thread's callbacks, which `guarded(..)` writes and the watchdog thread reads | once per process |
| `crates/ide-core/src/diag.rs` | `HOOK` | where reports go, installed by the app | install-once hook |
| `crates/ide-core/src/diag.rs` | `SEEN` | how many reports of each kind passed in the current window, from every thread | once per process |
| `crates/ide-core/src/identity.rs` | `IDENTITY` | the app's name and data folders | once per process |
| `crates/ide-core/src/lane.rs` | `DISK` | the disk lane | worker threads |
| `crates/ide-core/src/lane.rs` | `PREVIEW` | the previews' disk lane | worker threads |
| `crates/ide-core/src/lane.rs` | `READS` | the lane of reads the user waits for | worker threads |
| `crates/ide-core/src/lane.rs` | `UPKEEP` | the lane of upkeep such as flushing stores | worker threads |
| `crates/ide-core/src/lane.rs` | `WORK` | the lane of computing work | worker threads |
| `crates/ide-core/src/main_lane.rs` | `MAIN` | the thread that stands in for the main thread where there is none | worker threads |
| `crates/ide-core/src/memory.rs` | `PENDING` | whether free pages are about to be handed back | once per process |
| `crates/ide-core/src/paths.rs` | `HOME` | the user's home folder, read once | cache |
| `crates/ide-core/src/redact.rs` | `ASSIGNED` | a compiled regex | cache |
| `crates/ide-core/src/redact.rs` | `BEARER` | a compiled regex | cache |
| `crates/ide-core/src/redact.rs` | `KEY` | a compiled regex | cache |
| `crates/ide-core/src/redact.rs` | `KEY_REST` | a compiled regex | cache |
| `crates/ide-core/src/redact.rs` | `TOKENS` | a compiled regex | cache |
| `crates/ide-core/src/redact.rs` | `URL_PASSWORD` | a compiled regex | cache |
| `crates/ide-core/src/settings_listeners.rs` | `LISTENERS` | the callbacks the app installs for writes of a setting, called on the writing thread | install-once hook |
| `crates/ide-core/src/signpost.rs` | `LOG` | the log of Points of Interest | once per process |
| `crates/ide-core/src/store.rs` | `CHANGING` | nothing; held while a store reads, changes and publishes a file's snapshot | lock |
| `crates/ide-core/src/store.rs` | `FILES` | the one snapshot of each settings file, shared by every store of it on every thread, with what is not written yet | once per process |
| `crates/ide-core/src/store.rs` | `WRITING` | nothing; held while a file is written | lock |
| `crates/ide-core/src/system/apple.rs` | `SPACE` | the most bytes a process's arguments take, asked of the system once | cache |
| `crates/ide-core/src/timer.rs` | `SHARED` | the timer thread and its queue | worker threads |
| `crates/ide-dap/src/session/mod.rs` | `NEXT` | the number of the next debug session | serial |
| `crates/ide-dap/src/session/stop.rs` | `LIVE` | the debug sessions that have not ended, so quitting stops their adapters | once per process |
| `crates/ide-document/src/anchor.rs` | `NEXT` | the number of the next document | serial |
| `crates/ide-document/src/disk/write.rs` | `COUNTER` | the number of the next temporary file | serial |
| `crates/ide-document/src/document.rs` | `LAST` | the last version number handed out | serial |
| `crates/ide-document/src/recovery.rs` | `COUNTER` | the part of a recovery copy's name that keeps two of one moment apart | serial |
| `crates/ide-git/src/thread_trees/read.rs` | `CACHE` | the thread trees read last, by worktree | cache |
| `crates/ide-health/src/liveness.rs` | `INSTALLED` | the main thread's heartbeat, which the watchdog thread reads | once per process |
| `crates/ide-health/src/startup.rs` | `AT` | when the launcher started the app | once per process |
| `crates/ide-leitstand/src/test_services.rs` | `NEXT` | the number of the next test service | serial |
| `crates/ide-process/src/reaper.rs` | `REAPER` | the thread that reaps the app's children | worker threads |
| `crates/ide-process/src/supervisor.rs` | `GLOBAL` | the app's supervisor of child processes | once per process |
| `crates/ide-project/src/file_list.rs` | `KEPT` | the Quick Open walks kept for folders a watcher follows, made again after a change | cache |
| `crates/ide-project/src/prewarm.rs` | `READ_AHEAD` | the lane that reads files ahead | worker threads |
| `crates/ide-project/src/trust.rs` | `WRITING` | nothing; held while the trusted folders are written | lock |
| `crates/ide-remote/src/connection.rs` | `NEXT` | the number of the next ssh control socket | serial |
| `crates/ide-remote/src/registry.rs` | `BINS` | the stand-ins' folders of the remote workspaces, which every start of an agent on any thread checks | worker threads |
| `crates/ide-remote/src/registry.rs` | `MAPS` | the remote workspaces' folders there, which every thread translating a path reads | worker threads |
| `crates/ide-remote/src/registry.rs` | `OPEN` | the remote workspaces whose connection is open, which every start of an agent on any thread checks | worker threads |
| `crates/ide-secrets/src/bounded.rs` | `KEYCHAIN` | the keychain's one thread, so it asks one question at a time | worker threads |
| `crates/ide-session/src/agents.rs` | `OFFER` | which agents new tabs offer, as last read from the settings | cache |
| `crates/ide-suggest/src/complete.rs` | `EMPTY` | the empty spec | cache |
| `crates/ide-suggest/src/delayed.rs` | `FOUND` | what the dynamic sources found, for a few seconds | cache |
| `crates/ide-suggest/src/delayed.rs` | `GENERATIONS` | each asker's newest request, which the pool's threads check | worker threads |
| `crates/ide-suggest/src/delayed.rs` | `POOL` | the suggestions' pool | worker threads |
| `crates/ide-suggest/src/installed.rs` | `ASKED` | the folders and paths the pool is looking at | worker threads |
| `crates/ide-suggest/src/installed.rs` | `PATHS` | whether each path looked at leads to a folder or a program | cache |
| `crates/ide-suggest/src/lib.rs` | `LOADING` | the specs being parsed ahead | worker threads |
| `crates/ide-suggest/src/next_command.rs` | `TABLE` | Homebrew's list of which formula installs which programs, read once | cache |
| `crates/ide-suggest/src/programs.rs` | `PROGRAMS` | how the app runs a program for a suggestion | install-once hook |
| `crates/ide-suggest/src/spec.rs` | `CACHE` | the parsed specs | cache |
| `crates/ide-suggest/src/spec.rs` | `GIVEN` | where the app said the specs are | install-once hook |
| `crates/ide-suggest/src/spec.rs` | `SPECS` | the specs file, mapped once | cache |
| `crates/ide-syntax/src/highlight/queries.rs` | `COMPILED` | each grammar's compiled queries for colours | cache |
| `crates/ide-syntax/src/objects.rs` | `COMPILED` | each grammar's compiled query for text objects | cache |
| `crates/ide-terminal/src/integration.rs` | `PREPARED` | the folders whose shell integration scripts are written | cache |
| `crates/ide-terminal/src/loads.rs` | `LANE` | the threads that read and decode the terminals' images | worker threads |
| `crates/ide-thread/src/model.rs` | `COUNTER` | the part of a thread id that keeps two ids of one moment apart | serial |
| `crates/ide-ui-common/src/unattended.rs` | `UNATTENDED` | whether nobody sits at the Mac, set at launch | once per process |
| `crates/ide-vt/src/devserver.rs` | `AT` | a compiled searcher | cache |
| `crates/ide-vt/src/devserver.rs` | `ON` | a compiled searcher | cache |
| `crates/ide-vt/src/devserver.rs` | `SCHEME` | a compiled searcher | cache |
| `crates/ide-vt/src/host.rs` | `NAME` | this Mac's host name, read once | cache |
| `crates/ide-vt/src/style.rs` | `NEXT` | the number of the next set of styles | serial |
| `crates/ide-connectors/src/recipe.rs` | `ALL` | the recipes this build brings, read once | cache |
| `crates/ide-ui-central/src/host.rs` | `HOST` | the central workspace's tab's and page's `Host` | install-once hook |
| `crates/ide-ui-mac-sources/src/host.rs` | `HOST` | the `Host` of the page of the Mac's sources and its sheet | install-once hook |
| `crates/ide-ui-mac-control/src/host.rs` | `HOST` | the `Host` of the page of the use of the Mac | install-once hook |
| `crates/ide-ui-connectors/src/host.rs` | `HOST` | the connectors page's `Host` | install-once hook |
