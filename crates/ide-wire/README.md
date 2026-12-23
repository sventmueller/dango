# ide-wire

What Dango's clients and its background server say to each other, on one page that is enough to write a small client. The server holds terminals, agent sessions, tabs and workspaces, and goes on with them when every client is gone; any number of clients show them at the same time.

```mermaid
sequenceDiagram
    participant C as client
    participant S as server
    C->>S: connection/hello: protocols, capabilities, limits
    S-->>C: the one protocol, its capabilities and limits, its instance
    C->>S: workspace/list
    S-->>C: the workspaces with their revision
    Note over S: another client renames one
    S-)C: workspace/changed: the new revision
    C->>S: workspace/list
    S-->>C: the workspaces as they are now
```

## Frame

A connection is a stream of bytes in both directions. On the server's own machine it is the Unix socket `server/server.sock` in the data folder, `~/Library/Application Support/local.agentide` on a Mac and `~/.local/share/local.agentide` under Linux; where that path is too long for a socket, the file `socket-folder` beside it names the folder the socket is in. From another machine it is the same socket through `ssh <machine> ide-server bridge`, or TLS after [pairing](#pairing). A frame is a header with the length of the body in bytes, an empty line and the body, one JSON object in UTF-8, as in the Language Server Protocol:

```text
Content-Length: 51\r\n
\r\n
{"jsonrpc":"2.0","id":2,"method":"connection/ping"}
```

## Envelope

It is JSON-RPC 2.0 without batches. A request has an `id`, a whole number its sender counts up, a `method` and `params`; its answer has the same `id` and either `result` or `error`, and answers may come in any order. A notification has no `id` and is not answered. The server may ask the client something in the same way, by a request with an id of its own.

Methods are named `subject/verb`. `params` and `result` are always objects, and a request or a notification with nothing to say may leave out its `params`. A field that ends in `_ms` is a time in milliseconds since 1970 or a duration in milliseconds. No number is above 2^53, so that every language reads it exactly. An enum whose variant carries something is an object with the variant as its one field, `{"rename":{"title":"Build"}}`, and one that carries nothing is its name, `"fork"`.

In an `error`, `message` is for the user to read and `data` for the program: `data.code` is always there and names the reason, `failed` where no other code fits, and only with `data.passing` may the same call come again and get another answer. Further fields of `data` belong to the code.

## Handshake

The first call is `connection/hello`. The client says its `kind`, the protocols it speaks, its `capabilities`, the `limits` it has and, as `now_ms`, what its clock shows; the server answers with the one protocol both use, its own capabilities and limits, and `instance`, which changes with every start of the server. It is refused as `no_common_protocol`, with the `protocols` the server speaks in `error.data`, which tell the side that needs an update, or as `bad_hello` where the server cannot read it; either way the connection ends.

The frame, the hello with its `protocols` and this refusal keep their form in every protocol to come, so that two sides of any age can tell each other that they do not fit.

A connection for the bytes of a terminal begins with `terminal/attach` in place of the hello. Its answer names the `protocol` of the server, and after it both sides send the terminal's plain bytes and no frames any more. Where the server names the capability `frames`, the attach may ask for `frames` with `history_bytes`: then both sides send small binary frames ([`frames.rs`](src/frames.rs)), which carry the terminal's size, what runs in front and its end beside the bytes, and the client sends one at least every 30 seconds.

A capability is mostly the name of a subject: call the methods of a subject only where the other side names it, and name a subject yourself to hear its news. Three more concern the connection: `events` for a client that reads notifications and requests at any time, `heartbeat` for one that sends `connection/ping` often enough never to be silent for the `silence_ms` of the server's limits, and `pieces` for one that puts large frames together from parts (`ide-process`, `framing.rs`). A small client names `events` and its subjects.

Each side may name its `limits`; what it leaves out, it does not limit.

| Limit | What it means |
|---|---|
| `message_bytes` | the largest message this side takes, whole or put together from pieces; an answer above it is refused as `too_large`, and news above it end the connection |
| `piece_bytes` | the largest single frame of a message that comes in pieces; only beside `pieces` |
| `silence_ms` | how long the other side may send nothing before it counts as gone; only beside `heartbeat` |
| `once_ms` | how long the server remembers a `once` |

### Pairing

A device pairs once, by a code of six digits that `ide-server pair` or `device/code` shows for a few minutes: over TLS 1.3 both sides run CPace with it, bound to this TLS session, so that the code never crosses the wire. The device gives the server the public half of a key it made and keeps the fingerprint of the server's certificate. From then on it shows that key as its TLS client certificate, takes no other server certificate, and begins with the hello as on the socket ([`ide-wire-net`](../ide-wire-net/src/lib.rs) has the frames before it).

## Subjects

| Subject | What it is | Calls | News |
|---|---|---|---|
| `connection` | this connection | `hello`, `ping`, `after` | |
| `server` | the server itself, its version and what runs in it | `status`, `restart`, `shutdown` | `clients`, `ending` |
| `workspace` | the folders the user works in, and whether they are trusted | `list`, `create`, `rename`, `move`, `trust`, `remove`, `folders` | `changed` |
| `tab` | the agents and terminals open in a workspace | `list`, `open`, `start`, `rename`, `move`, `register`, `close` | `changed` |
| `terminal` | programs in a terminal | `list`, `open`, `attach`, `resize`, `close` | `changed`, `front`, `ended` |
| `session` | conversations with an agent | `list`, `start`, `end`, `state`, `thread`, `send`, `steer`, `delivery`, `stop`, `stop_task`, `answer_permission`, `answer_questions`, `answer_plan`, `offer`, `settings`, `set_mode`, `set_setting`, `set_model`, `set_effort`, `conversation`, `count_context`, `task_output`, `move_to_background`, `has_work`, `end_if_idle`, `commands`, `run_command`, `revert`, `rewind_files`, `compact`, `fork`, `rename`, `archive`, `delete`, `write_instructions`, `plan` | `changed` |
| `feed` | what a client reads a session's thread and its news by | `open`, `read`, `close` | `fed` |
| `agent` | what the agent of a session has beside the conversation: its account, settings, plugins, servers | `usage`, `remote`, `set_remote`, `shares_remote`, `pair_phone`, `sign_in`, `conversations`, `sign_out`, `account`, `abilities`, `status`, `export`, `send_feedback`, `ask_aside`, `review`, `settings`, `set_setting`, `set_style`, `features`, `set_feature`, `apps`, `skills`, `set_skill`, `goal`, `set_goal`, `clear_goal`, `memory`, `clear_memory`, `auto_memory`, `set_auto_memory`, `permissions`, `add_rule`, `remove_rule`, `hooks`, `add_hook`, `replace_hook`, `remove_hook`, `plugins`, `install_plugin`, `set_plugin`, `remove_plugin`, `add_market`, `update_market`, `remove_market`, `servers`, `add_server`, `remove_server`, `set_server`, `reconnect_server`, `sign_in_server`, `answer_server_sign_in`, `sign_out_server` | |
| `own` | what the agent that comes with Dango may do in a session | `policy`, `set_profile`, `set_approval`, `set_sandbox`, `revoke_grants` | |
| `device` | the computers and phones that may connect | `list`, `code`, `enroll`, `revoke` | `changed` |
| `network` | whether the server listens in the network | `status`, `set` | |

The same verb means the same everywhere: `open` makes something a client shows or follows, a tab, a terminal or a feed, and `close` takes it away; `start` sets an agent to work, in a tab or a session, and `end` stops it; `set_…` changes one setting, which the method without `set_` reads where there is one, and the thread or `session/settings` otherwise.

Every call of `agent`, `own` and `feed`, and every call of `session` but `list` and `start`, names its `session`. A call of `agent` also names the `folder` whose settings, plugins and memory it is about, mostly that of the session; only `usage`, `remote`, `set_remote`, `shares_remote`, `pair_phone` and `sign_in` do without. To leave the choice of the program and its environment to the server, open a tab instead of starting a session: `tab/open` takes the name of the agent alone.

### Following a session

`feed/open` gives a feed with the whole thread; with the same `key`, a text the client chooses for each view, it gives the same feed again instead of one more. `feed/fed` says that something new waits, and `feed/read` takes it: a batch with a `patch` of what changed, or with the whole `thread`, where the client asks for that or the server has no smaller way to say it. Where nothing is new the `patch` is empty. A `batch` that is null means that the server does not have this feed, as after a lost connection or a new start of the session: the client opens one again. `feed/close` lets the feed go and leaves the session as it is.

A thread holds its entries in the order they are shown, in `main` and, for each subagent, in `lanes`. An entry has a number, `entry`, that stays, and a `kind` with the one field that tells what it is. In a patch, `entries` holds each entry that is new or changed, whole, in place of the one the client has; `grown` the `text` to put behind the text of an entry, which the client holds up to `from`, counted in bytes of UTF-8: the `markdown` of an `agent_message`, the `text` of a `thought` or the `stdout` in the terminal output of a `tool_call`; `tails` the same for the output of an item of `background`, named by its `task`; `order` every timeline whose entries came, moved or went, with all their numbers, its `lane` either `"main"` or `{"subagent":"…"}` with the key of `lanes`. `head` holds the plain fields of the thread, always all of them; `usage` holds both `usage` and `rate_limits` of the thread; `todos`, `subagents` and `background` stand for the fields of that name. Each of these four is null where nothing changed. A field that is null may also be missing, here and in every other message.

Each batch carries its `mark`. Its `generation` goes into the next `feed/read`; where its `base` is not the `revision` of the batch before, one got lost, and the client asks for the `whole` thread. `changes` and `signals` tell a client what to draw anew and what happened, and a small one needs neither.

An agent that asks something waits for it as an entry whose `state` is `pending`: a `permission_request`, a `question` or a `plan_approval`. It is answered by `session/answer_permission`, `session/answer_questions` or `session/answer_plan` with its `request`. A permission takes the `answer` `{"allow":{}}`, `{"deny":{"reason":"…"}}`, `{"option":{"index":0}}` for one of its `options`, or `"dismiss"`; questions take `answers`, `[{"question":"…","answer":"…"}]`; a plan takes the `answer` `"approve"`, `"reject"` or `{"revise":{"changes":"…"}}`.

An add-on is a subject as well: `orders`, `phone` and `window` are those of this server, and others take a name after a domain of their own, as in `org.example.weather/today`. Every call is in [`src/call.rs`](src/call.rs), those on a session in [`src/session/verbs.rs`](src/session/verbs.rs), every notification in [`src/event.rs`](src/event.rs), every code in [`src/refusal.rs`](src/refusal.rs).

## Four rules

1. **Ids.** The server gives every thing its id, and the field has the name of the subject everywhere: `workspace`, `tab`, `terminal`, `session`, `device`. An id is never used for another thing, and nothing is to be read out of it. After a change of `instance`, terminals and sessions are new.
2. **Revisions.** Every list, of workspaces, of a workspace's tabs, of terminals, sessions and devices, has a `revision`, which rises with every change of what it shows. `changed` tells the new one, and the client asks for the list again. A call that puts something in another place or gives it another name carries the revision the user saw; it is refused as `outdated` when the list has moved on.
3. **Once.** A call that would do something more when it comes twice carries `once`, a random text of at most 256 bytes the client makes before its first try; `session/send` and `session/steer` are refused as `malformed` without one; every other call may simply come again, as it finds done what it asks for or is refused as `outdated` or `gone`. After a lost connection the client sends the same call with the same `once` again: it takes effect at most once, and the answer is that of the first time. The server remembers it for the `once_ms` of its limits. `connection/after` with the `method` and the `once` asks what became of such a call without sending it, and is refused as `unheard` where the server never got it.
   - Refused as `running`, the first call still runs: send it again a little later with the same `once`.
   - Refused as `unclear`, the call may have taken effect and nobody can tell, or it did and the answer was too large to keep: do not send it again, but read the thread or the list it would have changed, and where it did not, make it anew with another `once`.
   - Begin a `once` with the time in milliseconds since 1970 and a dash, as in `1797684033108-81c2`, and tell `now_ms` in the hello: then a server that lost its memory of earlier calls still sees that yours is new and never refuses it as `unclear`.
4. **Unknown things.** Skip a field, a notification and a capability you do not know, and treat a variant you do not know as something you cannot show. Never end the connection for it. A method the other side does not know is refused as `unknown`, params it cannot read as `malformed`, and the connection goes on.

## Goldens

The goldens are the contract of the format: every call, reply, event and method on a session (`crates/ide-wire-types/tests/golden/`), and every command, answer and control event of `ide-session` that a session carries (`crates/ide-session/tests/golden/`), stand there as this build writes them, and the tests compare byte for byte and read each file back. A golden that differs is a change of the protocol, which needs a decision against the compatibility both ways from protocol 6 on; only after it are they written anew, with `GOLDEN_UPDATE=1 cargo test -p ide-wire-types golden` and `GOLDEN_UPDATE=1 cargo test -p ide-session --test golden`, once more with `--features orders,own-agent`, and their diff is reviewed.

## Example

A client that shows workspaces makes one, comes too late with a new name, and calls something this server does not have. Then it trusts the folder, starts an agent there, sends it a prompt, reads the beginning of the answer and then what it grew by. The agent asks for something, and the client allows it. `→` is what it sends, `←` what it gets; fields, entries and news it can skip are left out. A test runs this against a real server (`crates/ide-server/tests/readme.rs`).

```text
→ {"jsonrpc":"2.0","id":1,"method":"connection/hello","params":{"kind":"notebook","version":"0.1","protocols":{"oldest":6,"newest":6},"capabilities":["events","workspace","session","feed"],"now_ms":1797684033000}}
← {"jsonrpc":"2.0","id":1,"result":{"instance":"5f1c","version":"1.0.49","protocol":6}}
→ {"jsonrpc":"2.0","id":2,"method":"workspace/create","params":{"folder":"/home/ada/garden"}}
← {"jsonrpc":"2.0","method":"workspace/changed","params":{"revision":1}}
← {"jsonrpc":"2.0","id":2,"result":{"workspace":"w7","folder":"/home/ada/garden","name":"garden","trusted":false}}
→ {"jsonrpc":"2.0","id":3,"method":"workspace/rename","params":{"workspace":"w7","name":"Garden","revision":1}}
← {"jsonrpc":"2.0","method":"workspace/changed","params":{"revision":2}}
← {"jsonrpc":"2.0","id":3,"result":{}}
→ {"jsonrpc":"2.0","id":4,"method":"workspace/rename","params":{"workspace":"w7","name":"Yard","revision":1}}
← {"jsonrpc":"2.0","id":4,"error":{"code":-32000,"data":{"code":"outdated","revision":2}}}
→ {"jsonrpc":"2.0","id":5,"method":"org.example.weather/today","params":{}}
← {"jsonrpc":"2.0","id":5,"error":{"code":-32601,"data":{"code":"unknown"}}}
→ {"jsonrpc":"2.0","id":6,"method":"workspace/trust","params":{"workspace":"w7","trusted":true}}
← {"jsonrpc":"2.0","id":6,"result":{}}
→ {"jsonrpc":"2.0","id":7,"method":"session/start","params":{"once":"1797684033108-81c2","launch":{"path":{"claude":{"program":"/usr/local/bin/claude"}},"folder":"/home/ada/garden","env":[{"name":"PATH","value":"/usr/bin:/bin"}],"trusted":true}}}
← {"jsonrpc":"2.0","id":7,"result":{"session":4001}}
→ {"jsonrpc":"2.0","id":8,"method":"feed/open","params":{"session":4001,"key":"notebook-1"}}
← {"jsonrpc":"2.0","id":8,"result":{"feed":31,"first":{"thread":{"main":[]},"mark":{"generation":77}}}}
→ {"jsonrpc":"2.0","id":9,"method":"session/send","params":{"session":4001,"once":"1797684033120-81c3","message":{"text":"Which beds need water?"}}}
← {"jsonrpc":"2.0","id":9,"result":{}}
← {"jsonrpc":"2.0","method":"feed/fed","params":{"session":4001}}
→ {"jsonrpc":"2.0","id":10,"method":"feed/read","params":{"session":4001,"feeds":[{"feed":31,"generation":77,"whole":true}]}}
← {"jsonrpc":"2.0","id":10,"result":{"feeds":[{"feed":31,"batch":{"thread":{"status":"running","main":[{"kind":{"user_message":{"text":"Which beds need water?"}}},{"entry":12,"kind":{"agent_message":{"markdown":"The toma","streaming":true}}}]}}}]}}
← {"jsonrpc":"2.0","method":"feed/fed","params":{"session":4001}}
→ {"jsonrpc":"2.0","id":11,"method":"feed/read","params":{"session":4001,"feeds":[{"feed":31,"generation":77}]}}
← {"jsonrpc":"2.0","id":11,"result":{"feeds":[{"feed":31,"batch":{"patch":{"grown":[{"entry":12,"from":8,"text":"toes."}]}}}]}}
→ {"jsonrpc":"2.0","id":12,"method":"session/send","params":{"session":4001,"once":"1797684041377-81c4","message":{"text":"Then water them."}}}
← {"jsonrpc":"2.0","id":12,"result":{}}
← {"jsonrpc":"2.0","method":"feed/fed","params":{"session":4001}}
→ {"jsonrpc":"2.0","id":13,"method":"feed/read","params":{"session":4001,"feeds":[{"feed":31,"generation":77}]}}
← {"jsonrpc":"2.0","id":13,"result":{"feeds":[{"feed":31,"batch":{"patch":{"entries":[{"kind":{"permission_request":{"request":"q-1","tool_name":"Bash","input":{"command":"open-valve 3"},"options":["allow_once","deny"],"state":"pending"}}}]}}}]}}
→ {"jsonrpc":"2.0","id":14,"method":"session/answer_permission","params":{"session":4001,"once":"1797684052960-81c5","request":"q-1","answer":{"allow":{}}}}
← {"jsonrpc":"2.0","id":14,"result":{}}
← {"jsonrpc":"2.0","method":"feed/fed","params":{"session":4001}}
→ {"jsonrpc":"2.0","id":15,"method":"feed/read","params":{"session":4001,"feeds":[{"feed":31,"generation":77}]}}
← {"jsonrpc":"2.0","id":15,"result":{"feeds":[{"feed":31,"batch":{"patch":{"entries":[{"kind":{"permission_request":{"request":"q-1","state":{"decided":{"allowed":{}}}}}}]}}}]}}
→ {"jsonrpc":"2.0","id":16,"method":"session/end","params":{"session":4001}}
← {"jsonrpc":"2.0","id":16,"result":{}}
```
