# ide-leitstand

The Leitstand's runtime (phase 13, E166, E167, E168): one `ide_factory::Factory` per trusted folder, each event an input with both clocks, the step's log entries on disk before its effects run, and the effects on the app's lanes: the sessions of the orders in one `ide_session::Registry` (E165), their worktrees and the orchestrator's git on one lane per repository with faults that go away by themselves tried again (E519), the gates in the sandbox, drafts (E219), intake from issues (E176), publishing (E177), the setup and its trial run (E227), what it learns of recurring orders (B47), the wake lock and the Mac's sleep (E169). Answers from other threads come back to the main thread by id through `Back` (E142, E143). What the views of `ide-ui-factory` show is decided in `ide-leitstand-model` and crosses the socket as `ide-leitstand-wire` writes it (E98); this crate passes both on as `model` and `wire`. `models` reads what names the agents' models.

The crate has no AppKit and no window. It reaches the app through two traits made of small ones by concern (E99): `Host` on the main thread, which the app context implements and the Leitstand reaches through `Back` (`WindowsHost`: whether a window shows a folder, the activity views, notifications; `ViewsHost`: the AI tabs' feed and a started draft; `SleepHost`: the Mac's sleep and wake), and `Services` from any thread, handed over at `Leitstand::bind` (`LoginHost`: the login shell's environment and its git, E10, E23; `TrustHost`: the user's trust, E22; `ForgeHost`: the CI panel's lane and clients, E177; `OwnAgentHost`: the own agent's model and configuration, E171). Child processes start through `ide_process::Supervisor` with the login shell's environment, and nothing a folder configures runs before the user trusts it.

```mermaid
flowchart LR
    app["app: windows, AI tabs, CI panel"] -->|"bind, attached, command, quit"| runtime["Leitstand"]
    views["ide-ui-factory"] -->|"model: List, BoardView, Detail"| model["ide-leitstand-model"]
    runtime -->|"Host: shows, notify, session_fed, watch_sleep"| app
    runtime -->|"Services: login, is_trusted, client, own_config"| app
    runtime -->|"Factory, Registry, worktrees, gates"| crates["ide-factory, ide-session, ide-git"]
```

The self-test's hooks are behind the feature `selftest`. The integration tests in `tests/` use them too: `tests/app` is a host without windows on a repository and a data folder of its own, whose main thread runs the runtime's jobs, so each test is a program with its own `main`.
