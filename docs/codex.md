# Codex over its app-server (E147)

Dango runs Codex through `codex app-server`, the protocol the Codex SDK builds on, and falls back to the `codex-acp` adapter (`docs/acp.md`) when that is not possible. The crate is `crates/ide-codex`; the AI tab's side is `crates/ide-ui-agent/src/codex.rs` and the overlays' management `crates/ide-session/src/manage/codex.rs` with `codex_map.rs`, `codex_plugins.rs` and the action commands `codex_actions.rs` beside it.

## Route

| Item | Value |
|---|---|
| Choice | The Codex entry of the agents (preset `codex-acp`); there is no second Codex agent |
| Tested range | Codex `0.167.0` and newer (`ide_codex::TESTED`); `codex --version` is read through the supervisor before each start. Release notes are read up to `version::NEWEST_CHECKED` (0.180.0); a newer release runs and is reported to the diagnostics, and what a later release than 0.167 brings is gated by `version::FEATURES` (E239) |
| Fallback | `codex` missing from the login shell's PATH, too old or unreadable: the tab starts `codex-acp` over ACP |
| Thread | Its agent stays `codex-acp`, so a restored thread opens the same choice; the Codex thread id is the thread's session id and goes to `thread/resume` |
| Self-test | The app itself is the server with `IDE_CODEX_TEST_SERVER` (`ide_codex::test_server`, only with the crate's feature `testing`, which the self-test build turns on; Tapa's self-test uses the same stand-in); `set_test_codex` replaces the route, and without it no Codex on the Mac starts |
| Trust | Every private app-server start ends its `-c` overrides with `projects={ "<folder>" = { trust_level = "untrusted" } }` for the workspace's folder, `trusted` only when the folder is trusted (E22, `Launch::trusted`), so an untrusted folder loads no `.codex/` configuration, hooks or MCP servers; a work order's bounds name their untrusted folders there instead |

## Framing and handshake

- One JSON-RPC 2.0 message per line on stdio, **without** the `"jsonrpc"` member (`wire.rs`). Not `ide-rpc`, which frames with `Content-Length`.
- `initialize` with `clientInfo` (name and version from the app's identity) and `capabilities.experimentalApi: true` (background terminals, shared Remote Control and the raw items below), then the notification `initialized`. Requests before that are refused by the server.
- Then `account/read`, `thread/start` or `thread/resume` (cwd, model, effort, approval policy, sandbox, and always `approvalsReviewer: "user"`, since 0.175 hands approvals of eligible OpenAI sessions to Codex' own reviewer when it is unset) and `model/list`.
- `thread/start` asks for `experimentalRawEvents`, which the server documents as internal; a server that refuses the field gets the request again without it. `thread/resume` has no such field, so a resumed thread shows no refused command of code mode.

## Turns

| Dango | Codex |
|---|---|
| Send | `turn/start` with the text and `localImage`/`mention` inputs, `clientUserMessageId` |
| Send while a turn runs | `turn/steer` with `expectedTurnId`; Codex reads it at its next step and ends a `wait` for subagents for it (measured on 0.179). A refusal (`-32600`: a review or a compaction runs, or the turn just ended) keeps the message, which goes out as the next turn (`session/turns.rs`) |
| Stop | `turn/interrupt`; before Codex named the turn, once it did |
| Model, effort | the next `turn/start`'s overrides (`set_model`, `set_effort`) |
| Mode | a preset of approval policy and sandbox (`ide_codex::MODES`: `read-only`, `auto`, `full-access`, the ids `codex-acp` uses) |
| Approval cards | `item/commandExecution/requestApproval`, `item/fileChange/requestApproval`, `item/permissions/requestApproval`; the answer's `decision` is `accept`, `acceptForSession`, `decline` or `cancel`; a request that cannot be read in full offers no `acceptForSession` (E516), while a network approval without a `command` is about the host and protocol of its `networkApprovalContext` |
| Questions | `item/tool/requestUserInput`, `mcpServer/elicitation/request` |
| Usage | `thread/tokenUsage/updated`, `account/rateLimits/updated` |
| Rewind (I6) | each user message is chained to its turn; rewinding before a later prompt sends `thread/revert {threadId, beforeTurnId}` and resumes the cut thread, before the first prompt a new thread starts; a message added to a running turn cannot be rewound to, as the revert drops whole turns; files go back through Dango's own checkpoints (E40), as `thread/revert` leaves them |
| History | `thread/list` of the folder after each start, kept in `codex-threads.json` of the data folder; the Agents panel lists the threads the app has not seen and continues them with Codex |

The items `agentMessage`, `reasoning`, `plan`, `commandExecution`, `fileChange`, `mcpToolCall`, `webSearch` and `contextCompaction` become the thread model's entries (`mapping.rs`, `mapping/cards.rs`). Tool cards carry the names Claude Code uses (`Bash`, `Edit`, `Write`, `WebSearch`), so every agent's cards read alike. The images in an `mcpToolCall`'s result, the file an `imageView` looked at and the picture of an `imageGeneration` become the card's pictures (E507); the last comes as base64 or only as the file in `savedPath`. Every model of Codex 0.173 runs in code mode (`tool_mode = code_mode_only` in `codex debug models`): it runs shell commands from a script tool, and the server sends no `commandExecution` item for a command its sandbox refused. `mapping/code_mode.rs` reads the script calls from `rawResponseItem/completed` and shows a command card for each command of a call that ended without an item, failed when the output names a non-zero exit code or "operation not permitted".

## Subagents and background terminals

`thread/started` with `parentThreadId` and the receiver ids of `collabAgentToolCall` identify descendants of the session. Each has one native subagent card, a nested timeline, status, token and tool counts, and its report. A `wait` or `sendInput` updates the existing agent instead of creating a second one. Child entries have their own keys; their status, usage, model and todo list cannot replace the main thread's. Their approval cards stay in their timeline and use the same answer controls. Unrelated threads of the shared server stay with their own client. Early child events are buffered within fixed size and count limits until ancestry is known; approval requests are deferred until then, so a fast child does not lose its opening output or have its first request rejected.

A worker reads all pages of `thread/backgroundTerminals/list` once a second, for the session and its descendants. Only listed PTY processes enter the head's background list; a command's `processId` alone does not mark it as background work. Output deltas feed the command card and the bounded output tail of the background task. A failed or incomplete list leaves the known tasks in place. They survive the end of the main turn; a command's end, a complete list without it, or the connection's end settles them. Servers without the optional API keep command cards and subagents, and stop polling.

The existing head buttons, work popovers and subagent cards show this state. Stop names the child's own turn in `turn/interrupt`, or one `processId` in `thread/backgroundTerminals/terminate`; it never interrupts the parent turn. Confined work orders keep subagents disabled and neither poll nor stop background terminals.

## Overlays (E146)

| Command | Codex |
|---|---|
| `/status` | release, account and plan, model, effort, folder, `account/rateLimits/read` (without limits for a key or a provider), usage from `account/usage/read` |
| `/export` | Dango's own thread as text |
| `/mcp` | `mcpServerStatus/list`; Reconnect `config/mcpServer/reload`; Sign in `mcpServer/oauth/login`; Add `config/value/write` on `mcp_servers.<name>` and a reload. Switching and removing stay in `config.toml` (greyed) |
| `/config` | the model, effort and mode as choices, the permission profiles of `permissionProfile/list` as a read-only row, the output style greyed (`personality` is deprecated); `config.toml` to open |
| `/memory` | `AGENTS.md` of the project; the automatic memory through `thread/memoryMode/set`, its state from `memory/status`, Reset `memory/reset` after a confirmation (all three experimental) |
| `/skills` | `skills/list`, `skills/config/write` |
| `/plugins` | `plugin/list`, `plugin/read`, `plugin/install {pluginName, marketplacePath \| remoteMarketplaceName}` (its `appsNeedingAuth` named in the overlay's notice), `plugin/uninstall`, `marketplace/add\|remove\|upgrade`; user scope only |
| `/hooks` | `hooks/list`, read only: event, matcher, handler, file, trust and errors; changes stay in Codex's files (greyed) |
| `/permissions` | no rules: Codex knows permission profiles instead; adding and removing greyed |
| `/btw` | a side thread, see below |
| `/logout` | `account/read`, `account/logout` |
| `/bug` | `feedback/upload` with the logs, after a confirmation that names what goes to OpenAI (R43) |

A permission profile is not chosen here: `turn/start` refuses `permissions` together with `sandboxPolicy` ("`permissions` cannot be combined with `sandboxPolicy`", measured on 0.172), and Dango's mode always sets the sandbox.

### Side questions (`/btw`)

After a completed turn the question forks the thread: `thread/fork {threadId, ephemeral: true, excludeTurns: true, lastTurnId, approvalPolicy: "never", sandbox: "read-only"}`, then `turn/start` on the fork. Before one, the fork fails ("no rollout found"), so a `thread/start` with `ephemeral: true` takes its place. The fork's `thread/started` carries `forkedFromId`, not `parentThreadId`, so it never becomes a subagent. Its notifications go to the side collector before the foreign-thread check and the mapper, its requests are declined at once, and the answer is the text of its `item/agentMessage/delta`s up to `turn/completed`; then `thread/unsubscribe`. One question at a time, five minutes each; the last 16 side threads stay known so late messages are dropped.

## Commands (E203)

Codex's app-server reads no slash commands, so the tab maps Codex's own ones to its methods; overlays and actions win over text:

| Command | Codex |
|---|---|
| `/review [text]` | `review/start {threadId, target}`: uncommitted changes, a base branch, a commit or custom instructions (with text it starts at once as custom) |
| `/compact` | `thread/compact/start` |
| `/goal [objective]` | `thread/goal/get\|set\|clear`, always with `origin: "user"`; `thread/goal/updated\|cleared` refresh the overlay; ephemeral threads have no goal |
| `/fork` | `thread/fork`, the copy opens in a tab of its own |
| `/rename [name]` | `thread/name/set` |
| `/init` | a fixed prompt that has Codex write `AGENTS.md` |
| `/archive`, `/delete` | `thread/archive`, `thread/delete` after a confirmation; the tab closes and the thread leaves `codex-threads.json`; on the shared server it disappears on the phone as well |
| `/apps` | `app/list`, all pages, slow (connectors are fetched remotely) |
| `/experimental` | `experimentalFeature/list`, `experimentalFeature/enablement/set`: process-wide and only for the server's life, so greyed on the shared server (E148, R71) |
| `/plan` | toggles the composer's option Collaboration (Plan, Default), offered when the handshake's `collaborationMode/list` lists modes (experimental); the next `turn/start` carries `collaborationMode` with the current model |
| `/new`, `/clear`, `/diff` | a new Codex tab; the Git panel |

Aliases typed only: `/side` → `/btw`; `/ps`, `/stop`, `/subagents` → `/tasks`. Left out as terminal-only or not used by Dango: `/theme`, `/vim`, `/statusline`, `/copy`, `/mention`, `/quit`, `/rollout`, voice, `/worktree`, `thread/shellCommand` (no sandbox), using a rate-limit reset credit (costs money).

A method a release lacks (-32601, or -32600 naming an unknown variant or `experimentalApi`) greys its action with "This version of Codex can't do that." Stable since 0.167 are all methods above but `memory/*`, `thread/memoryMode/set` and `collaborationMode/*`, which the stand-in refuses unless `CODEX_TEST_SCENARIO=new`.

## Remote Control (E148)

The phone reaches only Codex's shared app-server, the daemon `codex app-server daemon` manages. Remote Control belongs to it, so it is on or off for every Codex session of the Mac, unlike Claude's, which is one session's.

| Item | Codex |
|---|---|
| Shared server | `codex app-server proxy` hands stdio through to the daemon's socket byte for byte (`Launch::shared`), only for a trusted folder and never for a work order, since the daemon keeps its own configuration and takes no trust override. The socket speaks WebSocket (`ws.rs`): the client sends the upgrade, waits for `101`, as the daemon never answers a connection whose frames came earlier, then sends each message as a masked text frame and answers pings; `-c` overrides do not reach the daemon |
| When | the daemon's saved choice `remoteControlEnabled` in `$CODEX_HOME/app-server-daemon/settings.json` is on (`ide_codex::remote::wanted`); `codex app-server daemon start` makes sure it runs, and if it does not start, the tab keeps a server of its own |
| On | the phone in the tab's head runs `codex remote-control start --json`, which starts the daemon, turns Remote Control on and saves that; a tab with a server of its own then moves to the daemon once the agent is done, resuming its thread there |
| State | `remoteControl/status/changed`, sent after `initialized` and on each change: `disabled`, `connecting`, `connected` with the `serverName` the phone shows, `errored` |
| Why errored | `errored` alone does not say why. The session then reads the daemon's last connection attempt from Codex's own log, `logs_2.sqlite` in `$CODEX_HOME` (read-only, on a thread of its own, at 0, 0.5, 2, 5 and 15 s while the status stays `errored`, `remote/daemon_log.rs`): a `409 Conflict` means another app-server of the Mac, such as the ChatGPT app's, holds Remote Control (`remote::Failure::Taken`), which the tab names; anything else stays `Failure::Unknown`, "Codex has no connection to OpenAI" |
| Pairing | `codex remote-control pair --json`: `manualPairingCode` and `expiresAt`, shown in an alert |
| Off | `remoteControl/disable`, saved for the daemon's next start; of the experimental API, which `initialize` asks for only on the shared server |
| Other clients | every connection hears the threads other clients start after it connected (`thread/started` with `parentThreadId`); the session keeps its own thread, the threads started from one it keeps, and its subagents' threads, and leaves the notifications and requests of every other thread to that client, unanswered |
| Process | the daemon is no child of the supervisor. Started by Dango it inherits the login shell's environment (E10, E23); one the Codex app or a terminal started keeps its own, which the commands Codex runs then get (R46) |
| Self-test | the stand-in answers `app-server proxy` as the shared server over WebSocket with a ping, refusing frames that come before its answer to the upgrade, and `remote-control start`, `remote-control pair` and `app-server daemon start` as the CLI, with the saved choice in its `CODEX_HOME`; the request `test/foreign` makes another client's thread ask for a command, and the scenario `taken` reports `errored` while `test_server::CodexLog` writes the daemon's log with a refused attempt |

## Schemas

`crates/ide-codex/tests/fixtures/schema/` holds the JSON schemas `codex app-server generate-json-schema` wrote for 0.167.0, `schema-0.172/` those of the methods E203 added (stable and experimental) with 0.172's request list; the tests check what the crate sends and reads against them. A newer release is taken as long as its handshake succeeds; the protocol is marked experimental (R41).
