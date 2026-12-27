# ide-ui-agent

The agent tab of both apps (phase 15, E204): one Claude, Codex, OpenCode or ACP session per tab, started in the base path of its workspace, with its timeline, composer, approvals, overlays (`/status`, `/mcp`, `/btw`, `/review`, `/goal` and the others of E146 and E203), action commands, rewinding, plan documents with comments (E178), Plan+, the activity lists of its session (through `ide-ui-activity`) and its status; the Agents panel with the folder's sessions, which only Dango shows. Behind the feature `own-agent` it runs Dango's own agent (E6), behind `checkpoints` it takes the checkpoint of the folder before each prompt, which rewinding brings back (I6); without them rewinding brings back the conversation, as the agent allows. Tapa enables no feature.

The crate knows a workspace only by its id and reaches it through the `WorkspaceHost` the app installs (`ide_ui_common::workspace_host`): its base path and trust, its tab bar, the status a tab shows in the sidebar, notices and the login shell's environment. Everything else of the app comes through `Host`: the terminal's recent output, an editor's selection, the files of the base path, what the user picked last for each agent, notifications, and, each with a default that does without it, whether an agent starts in an untrusted workspace, the windows a `@browser` page is looked for in, the Git panel for `/diff`, the Agents panel, the settings' panes, the store of MCP servers an ACP agent gets and dictation into the composer. Every tab runs its session in an `ide_session::Registry`: the app's, which `State::install_sessions` hands over (Dango, whose work orders run there too and whose tabs follow them with `attach`), else one the crate keeps (Tapa). The crate reaches the agents only through `ide_session`, whose `Handle`, `manage`, `agents`, `prepare`, `install`, `history` and `words` hold what one path offers; it names no type of the four connection crates.

An `AgentTab` holds its parts, each with its own state: the timeline, which parks its rows while out of view or off the screen and updates the cards of running entries in place, the composer with its suggestions, the menus and what they offered, the overlays, the launcher of its session, Remote Control of Codex and Claude, parking an idle Claude CLI, the notes about trust and a reached limit above the composer, Plan+ and the attention it asks for; commands, rewinding, handing a thread over to another agent (E584), plan documents and the own agent are functions of their modules. The self-test reads and drives a tab through its `Probe`. Formulas and diagrams in answers are drawn by Splat's hidden WebKit renderer and show as code until they are; pictures decode in Splat's sandboxed decoding service.

```mermaid
flowchart LR
    app["app: menu, palette, restored workspace"] -->|"open_agent(workspace, agent)"| tab["AgentTab"]
    tab -->|"start through ide_session::prepare"| registry["ide_session::Registry"]
    registry -->|"feed: snapshot, changes, signals"| tab
    tab -->|"WorkspaceHost: add_tab, set_tab_status, is_trusted"| workspace["the app's workspace"]
    tab -->|"Host: terminal, files, notices, choices, panels"| host["the app"]
    workspace -->|"AgentStatus"| sidebar["sidebar and tab bar"]
    orders["Dango: a work order's session"] -->|"attach(workspace, session)"| tab
```

The crate is made of parts that are crates of their own (E99), each reaching the app through a `Host` that `install` sets up from the app's: `ide-ui-agent-kit` (what the parts draw with: style, text size, Markdown and figures, pictures shown large), `ide-ui-agent-composer` (the composer, whose `Host` is the app's `ContextHost` and `DictationHost`), `ide-ui-agent-cards` (the cards of the timeline and the comments on a plan), `ide-ui-agent-model` (what a tab holds and decides without AppKit, its session and the flow of a prompt) and, behind `own-agent`, `ide-ui-agent-own` (the own agent's settings). The tab, its timeline, overlays, menus, plan documents, checkpoints and the Agents panel stay here, since they all reach the tab and the state of the agent tabs. The paths the apps use stay those of this crate, which re-exports what moved.

The API is documented in [`src/lib.rs`](src/lib.rs).
