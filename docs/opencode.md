# OpenCode over its v2 HTTP API (E147)

Dango runs OpenCode through `opencode serve`, the server the OpenCode SDK talks to, and falls back to `opencode acp` (`docs/acp.md`) when that is not possible. The crate is `crates/ide-opencode`; the AI tab's side is `crates/ide-ui-agent/src/opencode.rs` and the overlays' management `crates/ide-session/src/manage/opencode.rs` with `opencode_lists.rs` and the action commands `opencode_actions.rs` beside it.

## Route

| Item | Value |
|---|---|
| Choice | The OpenCode entry of the agents (preset `opencode`); there is no second OpenCode agent |
| Program | The one the preset finds: `opencode` on the login shell's PATH, else the version the app installed |
| Tested range | OpenCode `2.2.6` and newer (`ide_opencode::TESTED`); `opencode --version` is read through the supervisor before each start. Release notes are read up to `version::NEWEST_CHECKED` (2.6.7), whose schema (`packages/protocol/openapi.json` of the release) the crate's tests also pass, except the test server's answer to `session.generate`: it follows 2.2.6, which forbids the `tokens` and `cost` that newer releases require, and the crate reads only its `text`; a newer release runs and is reported to the diagnostics (E239) |
| Fallback | Too old, unreadable or missing: the tab starts `opencode acp` |
| Thread | Its agent stays `opencode`, so a restored thread opens the same choice; the OpenCode session id (`ses_…`) is the thread's session id and is loaded again on resume |
| Self-test | The app itself is the server with `IDE_OPENCODE_TEST_SERVER` (`ide_opencode::test_server`, only with the crate's feature `testing`, which the self-test build turns on; Tapa's self-test uses the same stand-in); `set_test_opencode` replaces the route, and without it no OpenCode on the Mac starts |
| Trust | A server for a folder that is not trusted (E22, `Launch::trusted`) starts with `OPENCODE_DISABLE_PROJECT_CONFIG` and `OPENCODE_DISABLE_CLAUDE_CODE`, so OpenCode reads neither the project's `opencode.json`, `.opencode/` and `AGENTS.md` nor its `.claude/` folder |

Measured on 2.2.6 (C0): `opencode serve --stdio` does not speak the API on stdio. It binds a free port of 127.0.0.1, prints `{"url":…}` and runs while its stdin stays open; the API is a new v2 under `/api/…`, not the v1 routes of the older documentation. The schema the crate is built and tested against is `crates/ide-opencode/tests/fixtures/openapi-2.2.6.json`, fetched from that server.

## Overlays (E146)

| Command | OpenCode |
|---|---|
| `/status` | release, protocol, mode, model, folder, the active providers (`GET /api/credential`, without secrets) |
| `/export` | Dango's own thread as text |
| `/mcp` | `GET /api/mcp`; the switch and Reconnect connect and disconnect; Add and Remove through `PUT`/`DELETE /api/experimental/mcp/{server}`; signing in to a server stays `opencode mcp auth` in the terminal (greyed) |
| `/config` | the agent as mode, the model and its variant as choices; `opencode.json` of the project to open |
| `/memory` | `AGENTS.md` of the project |
| `/btw` | `POST /api/session/{id}/generate {prompt}`: transient text from the session context, history unchanged; its tokens and cost count to the session; read with a 10-minute timeout |
| `/skills` | `GET /api/skill`, read only; the switch is greyed, as no route switches a skill |
| `/plugins` | `GET /api/plugin` after `POST /api/plugin/check`, state and source; Update through `POST /api/plugin/update {targets}` for package plugins; install, switch, remove and marketplaces greyed (OpenCode keeps plugins in `opencode.json`, and `PATCH /api/experimental/config` writes only `shell`) |
| `/permissions` | the saved permissions (`GET /api/permission/saved`), each under Allow, removed with `DELETE /api/permission/saved/{id}`; adding is greyed |
| `/logout` | the active providers of `GET /api/credential`; signing out removes the credential of the session's provider (`DELETE /api/credential/{id}`) after a confirmation; secret values are dropped when read |
| `/hooks`, `/bug`, `/output-style` | greyed with the reason: no hooks but plugins, no feedback route, no output styles |

Rewinding (I6): each user message is chained to OpenCode's message id from the answer to its prompt (or from the history on resume). Rewinding before a later prompt sends `POST /api/session/{id}/revert/stage {messageID, files: false}` and `/revert/commit`, then resumes the session; files go back through Dango's own checkpoints (E40). Before the first prompt a new session starts.

## Commands (E203)

`GET /api/command` lists the commands the server registered, its own (`init`, `review`, `goal`, …) and the user's from `.opencode/command`; they fill the `/` menu and a typed one runs through `POST /api/session/{id}/command {name, text}`, which answers 204 before the turn, whose events follow on the stream like a prompt's. Its user message gets its id from the first `session.inbox.enqueued` event; until then that turn cannot be rewound. Overlays and these actions win over a listed command of the same name:

| Command | OpenCode |
|---|---|
| `/compact` | `POST /api/session/{id}/compact` |
| `/fork` | `POST /api/session/{id}/fork`, the new session in a tab of its own |
| `/rename [name]` | `PATCH /api/session/{id} {title}` |
| `/archive`, `/delete` | `PATCH {archived: true}`, `DELETE` (also removes child sessions), after a confirmation; the tab closes |
| `/new`, `/clear` | a new tab with OpenCode |
| `/undo` | rewinds the last prompt (I6) |

A route the server does not know (405, or 404 without a tag or with `RouteNotFound`) counts as unsupported: the action is greyed with "This version of OpenCode can't do that."

## Process and framing

- `Session::start` spawns `opencode serve --stdio --port 0` through `ide_process::Supervisor` as `Kind::Agent`, in the project folder, with the login shell's environment of `Launch::env` (E10). Despite its name, `--stdio` does not speak the API on stdio: the server binds a free port of 127.0.0.1, prints one JSON line `{"url":"http://127.0.0.1:<port>"}` on stdout and runs while its stdin stays open. The session keeps stdin open for its life; closing it (`Session::stop`, or the supervisor's graceful step) ends the server, and the end of its stdout is how the session learns the process is gone.
- Every request is HTTP/1.1 to that address through the crate's own small client (`http.rs`, which says why not `ide-net`): JSON bodies, `Connection: close`, chunked or sized answers. Addresses other than 127.0.0.1 are refused. Location-scoped operations get the project folder as `?location[directory]=…`, and a new session names it as its `location`.
- Errors come as JSON with a `_tag` and a `message` (`ServerError`).

## Authentication

Each start makes a random password of 32 bytes from `/dev/urandom` and hands it to the server as `OPENCODE_SERVER_PASSWORD`; `OPENCODE_PASSWORD`, which OpenCode would prefer, and any password of the login shell are removed from the child's environment. Every request carries HTTP basic auth with the user `opencode` and that password; without it the server answers 401. The password never enters a log, the process label or `Debug` output, and the server removes it from the environment of the tools it runs.

## Handshake

On the thread `opencode-open`, in this order:

1. `opencode --version` through the supervisor (`version::probe`); below `TESTED` (2.2.6) the session reports `Unsupported` and stops the server.
2. The address line on stdout (30 s at most).
3. `GET /api/info` for the server's release.
4. `GET /api/event`, the event stream, before anything that has events, read from then on by `opencode-events`.
5. `GET /api/agent`, `/api/model`, `/api/model/default`, `/api/provider` for the project folder.
6. `POST /api/session` with the folder, `Launch::agent` and `Launch::model`; or for `Launch::resume` (an OpenCode session id, `ses_…`) `GET /api/session/{id}` and every page of `GET /api/session/{id}/message`, which become the thread's history, then the permissions (`GET /api/permission/request`) and forms (`GET /api/form`, the subagent sessions' too, found by their `parentID`) that still wait.
7. Without a default model and without models the session reports `SessionError::SignIn`: no provider is connected.

## Turns and settings

| Dango | OpenCode |
|---|---|
| `Session::send` | `POST /api/session/{id}/prompt` with `text`, images as `files` of `data:` URIs; from the answer to a turn's first prompt until the turn ends with `delivery: "steer"`; a prompt beside one still on its way out is refused as busy, so two never start two turns (`session/turns.rs`) |
| `Session::cancel` | open requests refused, then `POST /api/session/{id}/interrupt`; before the turn began, once `session.execution.started` arrives |
| Mode (`Session::set_mode`, option `mode`) | the agent: `POST /api/session/{id}/agent`; the modes are the agents that are neither subagents nor hidden, such as `build` and `plan`, the ids `opencode acp` uses |
| Option `model` (`provider/model`) | `POST /api/session/{id}/model` with a `Model.Ref` |
| Option `effort` (also `variant`) | the model's variant, the same call |
| `Session::answer` | `POST /api/session/{id}/permission/{per}/reply` with `once`, `always` or `reject`; a form's `Dismiss` is `DELETE /api/session/{id}/form/{frm}` |
| `Session::answer_questions`, `Session::answer_form` | `POST /api/session/{id}/form/{frm}/reply` |

Settings are shown at once and taken back with a notice if the server refuses them.

## Events and the thread

The stream is server-sent events, each `data` one `V2Event` (`{id, created, type, data, …}`, `created` in milliseconds). Events of other sessions (subagents, other clients) are left out by `data.sessionID`. Keys are `text:{message}:{ordinal}`, `reasoning:{message}:{ordinal}` and `tool:{message}:{call}`.

| Event | Thread |
|---|---|
| `session.execution.started` | status running; the turn's tally starts |
| `session.execution.succeeded`, `session.idle` | open text ends, the turn's tokens, cost and duration, status idle |
| `session.execution.failed` | an error notice (unless a step's came first), then as succeeded |
| `session.execution.interrupted` | an interrupted notice for `user`, an info notice for another reason, then idle |
| `session.step.started` / `.streamed` | activity "requesting" / none |
| `session.step.ended` | context used: the step's input, output, reasoning and cache tokens |
| `session.step.failed` | an error notice |
| `session.text.started` / `.delta` / `.ended` | an agent message, streaming, finished with the full text |
| `session.reasoning.started` / `.delta` / `.ended` | a thought, likewise, with its duration |
| `session.tool.input.started` | a pending tool card named as Claude Code names the tool |
| `session.tool.called` | the card's input, title and view, in progress; `todowrite` sets the to-do list instead, without a card, as Claude Code's `TodoWrite` shows |
| `session.tool.progress` | a command's output so far (`metadata.output`) |
| `session.tool.success` / `.failed` | completed with its output (terminal, diff from `metadata.files`, or text), its image files as pictures (E507) / failed with the error |
| `session.retry.scheduled` | a warning notice per assistant message |
| `session.compaction.started` / `.ended` / `.failed` | activity "compacting" / a compaction notice / an error notice |
| `session.usage.updated` | the session's tokens and cost in US dollars |
| `session.renamed` | the title |
| `session.agent.selected`, `session.model.selected` | mode, model and effort, and the capabilities |
| `permission.asked` | a permission request (`once`, `always` with the request's `save` patterns as the rule, `reject`; no `always` for a git command that destroys work, E27, nor for a request that cannot be read in full, E516), its tool card pending, status waiting |
| `permission.replied`, `form.replied`, `form.cancelled` | a request answered elsewhere is resolved |
| `form.created` | a question entry, one item per visible field, options from the field's options |
| `mcp.status.changed` | `Event::McpChanged` |
| `agent.updated`, `model.updated`, `provider.updated`, credential and integration events | the offers are read again |

Tool names: `shell`/`bash` → `Bash`, `read` → `Read`, `write` → `Write`, `edit` and `patch` → `Edit`, `glob` → `Glob`, `grep` → `Grep`, `webfetch` → `WebFetch`, `websearch` → `WebSearch`, `subagent`/`task` → `Task`, `question` → `AskUserQuestion`, `skill` → `Skill`; others keep their name.

The stream is volatile by the schema's contract: a slow reader loses it and events while it is down are missed. When it breaks while the server runs, it is opened again up to five times before the session reports the failure and stops the server.

## Management calls

`Session::info`, `Session::models`, `Session::agents`, `Session::providers`; MCP servers with `Session::mcp_servers` (`GET /api/mcp`), `Session::add_mcp` and `Session::remove_mcp` (`PUT`/`DELETE /api/experimental/mcp/{server}`), `Session::connect_mcp` and `Session::disconnect_mcp`; stored sessions with `Session::sessions`; `Session::fork`; `Session::export`; reverting with `Session::revert_stage`, `Session::revert_commit` and `Session::revert_clear`; `Session::credentials` without their secrets; `Session::rate_limits` for an OpenCode Go subscription; and `Session::request` for any other operation. Since E203 also `Session::generate`, `skills`, `plugins`, `check_plugins`, `update_plugins`, `saved_permissions`, `remove_permission`, `remove_credential`, `commands`, `run_command`, `compact`, `rename`, `archive` and `remove`; `SessionError::is_unsupported` tells a route the server lacks.

## Testing

`test_server` serves the subset of the API this crate uses on 127.0.0.1 with the same authentication and address line, and plays fixed turns; the binary `opencode-test-server` is it as an `opencode` executable. `tests/live.rs` starts the installed `opencode` instead and reads the lists and commands of E203 without a prompt; `make test-integration` runs it in the group `opencode`.
