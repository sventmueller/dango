<p><img src="assets/readme-icon.png" alt="Dango app icon" width="147" height="147"></p>

# Dango

**The native macOS editor for working with coding agents.**

Dango puts the code, the agents that change it and everything around them into one window, with each project a workspace in its sidebar, on this Mac or on a server over SSH: an editor with language servers and edit predictions, terminals, a browser, git, CI, a debugger and AI threads with Claude, Codex, Antigravity, OpenCode or an agent built into the app. The Software Factory turns a goal into a work order that agents plan, build and check while you approve the plan and accept the result, and the iPhone app keeps an eye on your agents when you are away from the Mac. Every agent works in the same timeline, asks before it changes files or runs commands, and leaves a checkpoint before each prompt, so you can review and rewind what it did message by message. Nothing a folder configures runs before you trust it, and text from outside reaches an agent marked as untrusted. Dictate into the editor and the message field, and the speech recognition can stay on your Mac. Dango is written in Rust on genuine AppKit controls, without Electron, speaks 35 languages, and has no telemetry.

[![Download Dango for macOS (Apple Silicon)](https://img.shields.io/badge/Download_Dango-Apple_Silicon-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg) [![Download Dango for macOS (Intel)](https://img.shields.io/badge/Download_Dango-Intel-0A84FF?style=for-the-badge&logo=apple&logoColor=white)](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)

**[Dango-arm64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-arm64.dmg)** (Apple Silicon), **[Dango-x86_64.dmg](https://github.com/sventmueller/dango/releases/latest/download/Dango-x86_64.dmg)** (Intel): signed and notarized by Apple, for macOS 14 or later on Apple Silicon and Intel.

**Found a bug?** [Open an issue](https://github.com/sventmueller/dango/issues/new) and say which agent and which kind of project it happened with.

[![Rust 2024 edition](https://img.shields.io/badge/Rust-2024_edition-000000?logo=rust&logoColor=white)](https://www.rust-lang.org) [![macOS 14 or later](https://img.shields.io/badge/macOS-14%2B-000000?logo=apple&logoColor=white)](https://www.apple.com/macos/) ![Apple Silicon and Intel](https://img.shields.io/badge/Mac-Apple_Silicon_%7C_Intel-333333?logo=apple&logoColor=white) [![AppKit via objc2](https://img.shields.io/badge/AppKit-objc2_0.6-147EFB?logo=apple&logoColor=white)](https://github.com/madsmtm/objc2) [![Agent Client Protocol](https://img.shields.io/badge/ACP-Agent_Client_Protocol-6E56CF)](https://agentclientprotocol.com) [![Language Server Protocol](https://img.shields.io/badge/LSP-3.17-0078D4)](https://microsoft.github.io/language-server-protocol/) [![Debug Adapter Protocol](https://img.shields.io/badge/DAP-debugger-0078D4)](https://microsoft.github.io/debug-adapter-protocol/) [![Terminal: Tapa](https://img.shields.io/badge/terminal-Tapa-F46D01)](https://github.com/sventmueller/tapa) ![35 interface languages](https://img.shields.io/badge/languages-35-4C9A2A) ![No telemetry](https://img.shields.io/badge/telemetry-none-4C9A2A) ![Signed with Hardened Runtime](https://img.shields.io/badge/Hardened_Runtime-signed-4C9A2A) [![License: MIT OR Apache-2.0](https://img.shields.io/badge/license-MIT_OR_Apache--2.0-4C9A2A)](#license)

[Bahasa Indonesia](assets/readme/id/README.md) · [Bahasa Melayu](assets/readme/ms/README.md) · [Català](assets/readme/ca/README.md) · [Čeština](assets/readme/cs/README.md) · [Dansk](assets/readme/da/README.md) · [Deutsch](assets/readme/de/README.md) · **English** · [Español](assets/readme/es/README.md) · [Français](assets/readme/fr/README.md) · [Hrvatski](assets/readme/hr/README.md) · [Italiano](assets/readme/it/README.md) · [Magyar](assets/readme/hu/README.md) · [Nederlands](assets/readme/nl/README.md) · [Norsk](assets/readme/no/README.md) · [Polski](assets/readme/pl/README.md) · [Português (Brasil)](assets/readme/pt_BR/README.md) · [Português (Portugal)](assets/readme/pt_PT/README.md) · [Română](assets/readme/ro/README.md) · [Slovenčina](assets/readme/sk/README.md) · [Slovenščina](assets/readme/sl/README.md) · [Suomi](assets/readme/fi/README.md) · [Svenska](assets/readme/sv/README.md) · [Tiếng Việt](assets/readme/vi/README.md) · [Türkçe](assets/readme/tr/README.md) · [Ελληνικά](assets/readme/el/README.md) · [Русский](assets/readme/ru/README.md) · [Українська](assets/readme/uk/README.md) · [עברית](assets/readme/he/README.md)‎ · [العربية](assets/readme/ar/README.md)‎ · [हिन्दी](assets/readme/hi/README.md) · [ไทย](assets/readme/th/README.md) · [한국어](assets/readme/ko/README.md) · [日本語](assets/readme/ja/README.md) · [简体中文](assets/readme/zh-Hans/README.md) · [繁體中文](assets/readme/zh-Hant/README.md)

## Contents

- [Features at a glance](#features-at-a-glance)
- [Requirements](#requirements)
- [Installation](#installation)
- [Getting started](#getting-started)
- [Workspaces](#workspaces)
  - [Remote workspaces](#remote-workspaces)
- [AI agents](#ai-agents)
  - [The timeline](#the-timeline)
  - [Permissions and modes](#permissions-and-modes)
  - [Checkpoints and worktrees](#checkpoints-and-worktrees)
  - [Tools for agents](#tools-for-agents)
  - [Handing a thread over](#handing-a-thread-over)
  - [Accounts](#accounts)
- [Software Factory](#software-factory)
- [Automation](#automation)
- [iPhone app](#iphone-app)
  - [Putting the app on your iPhone](#putting-the-app-on-your-iphone)
- [Editor](#editor)
- [Language servers](#language-servers)
- [Tests](#tests)
- [Debugger](#debugger)
- [Terminal](#terminal)
- [Browser](#browser)
- [Git](#git)
- [CI](#ci)
- [Containers](#containers)
- [Markdown](#markdown)
- [Dictation](#dictation)
- [Trust](#trust)
- [Sandbox](#sandbox)
- [Appearance and accessibility](#appearance-and-accessibility)
- [Languages](#languages)
- [Keyboard shortcuts](#keyboard-shortcuts)
- [Privacy and security](#privacy-and-security)
- [Where data lives](#where-data-lives)
- [Known limitations](#known-limitations)
- [Building from source](#building-from-source)
- [License](#license)

## Features at a glance

- **Every agent in one timeline.** Claude through its own `claude` command, Codex, Antigravity and OpenCode through the Agent Client Protocol, more from the ACP registry, and an agent built into the app for Anthropic, OpenAI, Google Gemini, OpenRouter, Ollama and LM Studio. Answers, tool calls, permission requests, plans, to-dos, subagents and background tasks look the same whichever agent runs.
- **Review and rewind.** Before each prompt Dango keeps a checkpoint. What an agent changed can be reviewed and rewound per message, and a thread can work in a git worktree of its own and hand its work over by merge or cherry-pick.
- **Agents that use Dango.** Every agent gets Dango's tools without setup: it starts and follows other agents, asks the language servers, looks at your page in a browser tab of its own and reads terminals and CI logs. Whatever has an effect asks you first. A thread at its limit goes on with another agent.
- **Workspaces, local and remote.** Every project is a workspace in the window's sidebar; one click switches, and the others keep running. A workspace can also live on a server: Dango connects with your own `ssh`, runs terminals, git and agents there and keeps a read-only copy on the Mac. Files, terminals, browser pages, AI threads, diffs and previews are macOS tabs, and a tab splits into panes. The sidebar holds Workspaces, Files, Search, Agents, Software Factory, Automation, Git, Tests, Debug, Containers and CI.
- **The Software Factory.** A work order is a goal with criteria you can check. Agents in fixed roles plan, build and review it in a worktree of its own; you approve the plan and accept the result, and nothing is merged without you.
- **Automation.** An agent's prompt, a script or a work order at the times you set, on this Mac or on a server, also while Dango is closed. Issues of GitHub and GitLab are carried out only after a maintainer released them.
- **The iPhone app.** Your workspaces, agent threads, work orders, git, CI, terminals and files on the phone, through your own iCloud: answer an agent's question, send a prompt, look at what it changed, or talk to the app in the car. It is not in the App Store yet; see [Putting the app on your iPhone](#putting-the-app-on-your-iphone).
- **A real code editor.** Syntax colours, several carets, folding, `.editorconfig`, language servers for 21 languages with completion, go to definition, references, rename, quick fixes and hierarchies, checkers and formatters that set themselves up, and edit predictions from GitHub Copilot or a local model.
- **Themes and extensions.** Colour themes, file icons, snippets and further languages from Zed's gallery, and windows as see-through as you like, one percent at a time.
- **Debugger, git and CI built in.** Breakpoints and stepping for Rust, C, C++, Swift, Go, JavaScript, TypeScript and Python; staging single hunks, branches, tags, stashes, conflicts, a commit graph and the history of a file; runs, jobs and logs from GitHub Actions and GitLab CI.
- **Tapa's terminal.** Command blocks whose output you copy, save or hand to an agent, an input field with suggestions from your history and the project, search through the whole history, pictures from Kitty, Sixel and iTerm2, and notifications and progress from the programs in it.
- **Careful with your folders.** A folder you have not trusted starts nothing: no git processes, language servers, hooks or agents. Destructive git commands are never allowed for good, and commits are checked for secrets.
- **Dictation.** Speak into the editor and the message field, online through OpenAI or Groq or locally with Whisper and Parakeet.
- **Native to the bone.** AppKit windows, tabs, menus and toolbars, TextKit 2 for the editor, Metal for the terminal, WebKit only in the browser tab. Dark mode, Increase Contrast and VoiceOver work as in every Mac app.
- **In your language.** The interface comes in 35 languages: Arabic, Catalan, Chinese (Simplified), Chinese (Traditional), Croatian, Czech, Danish, Dutch, English, Finnish, French, German, Greek, Hebrew, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Malay, Norwegian, Polish, Portuguese (Brazil), Portuguese (Portugal), Romanian, Russian, Slovak, Slovenian, Spanish, Swedish, Thai, Turkish, Ukrainian and Vietnamese.

## Requirements

- macOS 14 Sonoma or later, on Apple Silicon or Intel. Dango is developed and tested on macOS 27.
- For the AI threads, the agent you want to use; see [AI agents](#ai-agents).
- For language servers, checkers and formatters, which Dango loads by itself when you open a file in a trusted folder, only the toolchain of the language: Go, Rust, Ruby, .NET, and the Xcode Command Line Tools for clangd and sourcekit-lsp. Where one is missing, **Settings › Languages** shows the command that installs it. Debug adapters come when you ask: `dlv` needs Go, the JavaScript debugger Node.js, and `lldb-dap` the Xcode Command Line Tools.
- For edit predictions, a GitHub Copilot plan (the free one will do), or a fill-in-the-middle model in Ollama or LM Studio.
- For remote workspaces, `ssh` access to a Linux or macOS server with `sha256sum` or `shasum`, `find` and `mv`; nothing needs to be installed there.
- For the iPhone app, an iPhone with iOS 18 or later, signed in to the same Apple Account as the Mac, and for voice control your own OpenAI key.

## Installation

**From the disk image.** Each release has two disk images, `Dango-<version>-arm64.dmg` for Apple Silicon and `Dango-<version>-x86_64.dmg` for Intel, both signed with a Developer ID and notarized by Apple. Open the one for your Mac and drag Dango onto the Applications folder. Homebrew picks the right one with `brew install --cask sventmueller/tap/dango`.

**Updates.** Dango from the disk image keeps itself up to date with [Sparkle](https://sparkle-project.org). On the second launch it asks whether it may look for updates on its own; until you agree, it makes no request. **Dango › Check for Updates…** looks right away. Updates are signed with the app's own key, which Sparkle checks before it installs anything. A build of your own has no updater.

**From source.** See [Building from source](#building-from-source), then move `target/release/Dango.app` into `/Applications`.

**The terminal command.** **Dango › Install “dango” Command…** writes a small script to `~/.local/bin/dango`, without administrator rights; `~/.local/bin` must be on your `PATH`. Then `dango .` opens the current folder and `dango file.rs` a file. `dango --wait file.rs` returns once the file's tab is closed, so `git config --global core.editor "dango --wait"` writes commit messages in Dango, and `dango --diff old.rs new.rs` compares two files in a read-only tab. An update of Dango brings the installed command up to date; Dango never replaces a file there that it did not write itself.

## Getting started

1. **Open a folder** with ⌘O or `dango <folder>`. The first time, Dango asks whether you trust it (see [Trust](#trust)).
2. **The sidebar** switches between Workspaces, Files (⌘1), Search (⌘2), Agents (⌘3), Software Factory (⌘9), Git (⌘4), Tests (⌘5), Debug (⌘6), Containers (⌘8) and CI (⌘7); a right-click hides the ones you do not use, and ⌃⌘S folds the sidebar away.
3. **Every document is a tab** of the window, macOS's own tabs. The “+” at the end of the tab bar and ⌘T offer a new file, a terminal, the browser and each installed agent, also in a git worktree of its own; holding the “+” shows the same as a menu. **View › Panes** splits a tab to the right (⌃⌘T) or below (⌃⌥⌘T).
4. **Open Quickly** with ⌘P finds files, and with `#` the project's symbols; ⇧⌘F searches and replaces in the project.
5. **Talk to an agent** in an AI tab. ⌘Esc moves the keyboard focus into its message field and back.
6. **Settings** with ⌘, hold the pages General, Display, Extensions, Server, Editor, Terminal, Shortcuts, CI, Agents, Software Factory, Own Agent, Languages, Dictation and Prediction.

The toolbar holds back and forward through the places you edited (⌃- and ⌃⇧-), the branch, buttons for a new terminal, AI thread and browser tab, Split Right and Split Down, the terminal's input field, Open Quickly and the Activity overview, which lists everything that runs. The first tab of a workspace is its start page, with the project's branch, changes and CI state and the recent sessions to continue. **Open to the Side** in the context menu of a file shows a second document beside the first. After a restart, or a crash, every window comes back with its tabs, and editors with unsaved text come back with it. Images, audio, video, fonts and Office documents open in a tab through Quick Look, PDFs through PDFKit.

## Workspaces

The Workspaces panel at the top of the sidebar lists the projects of a window. A click switches to one while the others keep running, and a dot shows a workspace whose agents work or wait for you. Drag rows to reorder them; the context menu renames, reveals, copies the path or removes a workspace, and “+” offers recent folders and **Remote Computer…**. A folder you open joins the front window, **Window › New Workspace…** adds one, and ⌃⌘] and ⌃⌘[ switch to the next and previous. The windows come back with their workspaces at launch. **Settings › General › Workspaces in the sidebar** turns this off, and every folder gets a window of its own again.

### Remote workspaces

**Remote Computer…** in the Workspaces panel, or **File › Open Folder on Remote Computer…**, opens a folder on a server over SSH. Dango uses the system's `ssh` with your configuration and keys and installs nothing on the server. The row shows the account, the folder and whether the connection stands; its context menu reconnects, detaches or edits the connection, and the workspace reconnects after a restart.

- **On the server:** terminals, agents, saving, creating, renaming and deleting files, and git with status, staging, commits, stashes and push. The debugger runs there for Go, Node.js, Python and Rust (Rust needs LLDB on the server).
- **On the Mac:** a read-only copy of the folder that the file list, search, Open Quickly, the preview and the language servers read. Only Dango's mirror writes into it.
- **After you ask:** tests, Prettier, Docker, forwarded ports, CI, checkpoints and agents start on the server only after **Run on the Server…**, since they run the project's code there.

## AI agents

| Agent | How it runs | What it needs |
|---|---|---|
| Claude | the `claude` command, spoken to directly over its stream-json protocol | `claude` installed and signed in; Dango looks on the login shell's `PATH`, in `~/.local/bin`, `~/.claude/local`, `/opt/homebrew/bin` and `/usr/local/bin`. Signing in happens only in `claude` itself. Without it, or where it does not start, the thread goes on over ACP with the pinned `claude-agent-acp`, which Dango installs when you ask |
| Codex | `codex-acp` over the Agent Client Protocol (ACP) | Node.js and npm; Dango installs the pinned package when you ask |
| Antigravity | `agy acp` | your own `agy` on the `PATH`, or the pinned download, installed when you ask |
| OpenCode | `opencode acp` | your own `opencode` on the `PATH`, or the pinned download, installed when you ask |
| Other ACP agents | from the ACP registry, fetched only when you ask for it | whatever the registry entry names; entries without a checksum install only after you confirm |
| Own agent | built into the app, with tools for files, search, commands, diagnostics and web requests | an API key for Anthropic, OpenAI, Google Gemini or OpenRouter, kept in the keychain; Ollama or LM Studio on this Mac without a key; any server that speaks OpenAI's or Anthropic's API |

**Settings › Agents** shows which agents this Mac has, installs and uninstalls the others and their updates, and opens the ACP registry. Agents Dango installs are pinned to tested versions and checked against their published checksums (npm integrity or SHA-256); Dango runs no unversioned `npx` packages.

### The timeline

Every agent works in an AI tab with the same timeline: answers, tool calls with their output, permission requests, questions, plans to approve and comment on (⌥⌘K), to-dos, subagents and background tasks. Two buttons in the tab's header list the running subagents and background processes. Mention a file, `@terminal` or `@browser` to hand the agent its content. A green dot on the tab shows a session at work, a red one a session waiting for you, and a notification says when it finishes or waits while you look elsewhere. For Claude, the status line shows the context and the usage.

### Permissions and modes

New threads start in the mode “Manual”: the agent asks before it changes files or runs commands. For destructive git commands (`push --force`, `reset --hard`, `clean -fd`) Dango offers no “always allow”. The own agent keeps its “always allow” rules per project, lists them in **Settings › Own Agent** and asks for destructive git commands every time, whatever is stored; Claude and the ACP agents keep such rules in their own configuration. With “allow everything” and no sandbox, the thread shows a permanent warning.

### Checkpoints and worktrees

Before each prompt Dango keeps a checkpoint, as a commit under `refs/ide-checkpoints/` in the project's repository, or in its own folder for a project without git; a normal push or fetch never carries them. What an agent changed can be reviewed and rewound per message. A thread can work in a git worktree of its own: the Git panel shows what it changed and takes the work over by merge or cherry-pick.

A new worktree holds only what git keeps. What else it needs, a task of the project's `.dango/tasks.json` or `.vscode/tasks.json` with `"runOn": "worktreeCreate"` sets up, in a terminal behind the thread; `${worktreeRoot}` is the new folder and `${workspaceFolder}` the project's:

```json
{"tasks": [{"label": "Set up", "type": "shell",
  "command": "cp \"${workspaceFolder}/.env\" . && bun install",
  "runOptions": {"runOn": "worktreeCreate"}}]}
```

Several such tasks run one after the other. Without one, `copy` and `setup` under `[worktree]` in `.dango/factory.toml` apply, as they do for work orders. Both need a folder you trust.

### Tools for agents

The agents of your threads get Dango's own tools as they start, through a local MCP server called `dango`; their configuration files stay as they are. With them an agent

- reads other threads, also earlier ones and what they changed, terminals, CI runs, work orders and what is left of your subscriptions, sees what you have open and selected, shows you a file or a diff and sends you a notification;
- starts other agents in tabs of their own, at most three at once, follows them and stops them. One started this way works in the mode closest to that of the agent that started it and cannot start others. **Stop All** in the Agents panel stops them together;
- finds definitions, uses, callers, types, implementations, documentation and problems with the language servers Dango installed, starting the right one if none runs, renames across the project, formats, and moves files with their imports;
- runs your tests in the Tests panel and uses the debugger: breakpoints, single steps, variables and expressions, in a session you watch;
- uses a browser of its own with up to eight tabs and none of your logins: it reads pages, clicks, drags, types, fills forms, answers dialogs, uploads and downloads files, runs JavaScript, reads the console and the network requests, answers requests in the server's place, and shows a page in another size, dark or as an iPhone's browser. It takes pictures of the page, all of it or one element, and saves PDFs. An agent in a remote workspace opens the `localhost` of its own machine there;
- opens terminals, types into them and closes them, commits, pushes, runs CI jobs again, steers work orders and sets up automations.

Reading in the agent's own project asks nothing. Starting agents, running tests and programs, reading another project and each website beyond this Mac ask once per project, and pages embedded from other sites stay empty until their site is allowed; terminals, commits, pushes, CI, work orders, automations and each upload to a website ask every time. Uploads take only files of the project or of the browser's own folder, and none that look like keys or passwords. No tool answers permission requests, accepts work orders, trusts a folder or changes security settings. What you allowed can be taken back in **Settings › Agents**, where the tools can also be turned off, the browser, the language servers, and tests with the debugger separately.

Claude, Codex, OpenCode and Antigravity can use the tools from any other terminal too: Dango asks once whether to register itself with them, through their own `mcp add` command, and each has its switch on the same page.

### Handing a thread over

**Hand Over To** in a thread's header, in the context menu of the Agents panel and in the note about a reached limit opens a tab with another agent in the same folder. It gets the task, a shortened history and the changed files as its first message, and goes on. The agent before does not have to help, so this works at its limit; its thread stays and says who took it. An agent you ask to can hand its task over itself, with a summary of its own.

### Accounts

**Settings › Agents › Use Several Accounts** adds an account menu to the toolbar. It switches between your own `claude` or `codex` sign-in, further subscriptions, each signed in with `claude auth login` or `codex login` in a configuration folder of its own, and API keys, which stay in the keychain. The menu shows each subscription's five-hour and weekly limits, and new sessions and work orders use the account you chose.

## Software Factory

The Software Factory (⌘9) carries out work orders: a goal with criteria you can check, written by hand or taken from an issue with **Turn into Work Order** in the CI panel. **File › New Work Order…** opens a draft, which takes files, pictures and text, checked for secrets first. With planning, a planner writes the specification, may ask you questions or split the goal into two to eight sub-orders, and you approve it; directly, the builder starts at once. A single order is the light way for something small: one agent without planner or reviewer, criteria only if you like, then the project's checks and your acceptance. Agents in fixed roles, planner, builder, reviewer and helper, work in a git worktree of their own, and the project's checks and the reviewer run before you see the result.

The work order's tab shows what runs now, the diff with accept and discard per hunk, and the test report. You accept the result, and only then is it merged; on request the factory pushes the branch, opens a pull or merge request and comments on the issue, after gitleaks found no secret. Checks that need a database name its container image in `.dango/factory.toml` ([example](docs/phase-17.md#nachtrag-projekte-mit-testdatenbank)); Dango starts one per check with Docker and removes it afterwards, and the builder can ask for a check while it works. The first work order in a project sets the factory up with a trial run, and only a green one writes `.dango/factory.toml`. **Settings › Software Factory** sets the budget per work order, how many run at once, and whether paused ones resume after a restart.

## Automation

The Automation panel lists what runs by itself in the project, each with a switch, its next time and how it last went. Selecting one opens a tab where you set it up, run it now and read its last 30 runs. An automation is one of four things:

- **a prompt** to an agent in a tab of its own, in the permission mode you choose;
- **a script** with the environment of your login shell;
- **a work order** of the Software Factory, single or with planner and reviewer; none is created while the one before is still open;
- **released issues** of GitHub, GitLab, Forgejo or Gitea, up to the number per run you set, each as a single order.

It runs every so many minutes, on days of the week, once a month or a single time. Dango Server runs it, on this Mac or on the server of a remote workspace, so Dango itself can be closed; a Mac that slept through a time makes up for it once as it wakes. A run has a longest duration, an automation that fails three times in a row switches itself off, and **Pause All** holds every schedule of the server.

What needs you stands on top of the panel under **Waiting for you**: questions, changes to accept, failures and findings. An agent that found nothing to report stays quiet.

**An issue is carried out only after a maintainer released it.** Either you release it in the panel after reading its text, or, if you allow that for the project, a label does on GitHub and GitLab. Dango then checks who set the label, that this person is a maintainer or higher now, and that title and text have not changed since; if any of it cannot be told, the issue waits for your click. Comments are never read, and nothing goes to the repository before you accept it. Scripts and prompts run with your rights and without a sandbox; for work on text from others take a work order.

## iPhone app

The iPhone app shows the workspaces of all your Macs with their terminals, agent threads and work orders, and starts with what needs you: questions from agents, work orders waiting at a gate, failed pipelines and terminals. From the phone you can:

- **follow an agent thread,** send a prompt, answer its questions and permission requests, stop it or start a new one, and look at what it changed per checkpoint, with the diff and a rewind;
- **answer from a notification:** when an agent waits for a permission, the notification carries Allow and Deny;
- **look at git and CI,** commit and push in a trusted folder, re-run failed jobs or have an agent fix them;
- **read a terminal's last lines,** stop the running command, type a command when the shell waits, and open a new terminal;
- **follow and approve work orders** of the Software Factory;
- **browse the files,** read and edit text files up to 256 KB, create new ones, and preview pictures, PDFs, audio, video and documents up to 20 MB;
- **talk to the app** through OpenAI's Realtime API with your own key, for instance in the car over Bluetooth, and dictate into a thread's message field. A minute of conversation costs about 2 to 5 cents. Commits, pushes, rewinds and accepting a work order are not available by voice, and a permission is given only after the app read it back and you said yes.

There is no server of Dango's own: the Mac and the phone exchange their state and commands through the private iCloud database of your Apple Account. Turn on **Settings › General › iPhone › Connect to the iPhone App** on each Mac you want to see; while it is off, that Mac writes nothing to iCloud. The agents keep running on the Mac, so it has to be awake: a command for a Mac that sleeps waits up to ten minutes, and the app says when a Mac does not answer. Files outside the project and secrets such as `.env` never go to the phone.

### Putting the app on your iPhone

The app is not in the App Store yet. Until it is, it reaches an iPhone only built from source, signed by the Apple developer team that owns Dango's iCloud container, so that it can talk to the released Dango:

1. Prepare the Mac as in [Building from source](#building-from-source), with Xcode installed and rustup, which adds the iOS targets that `rust-toolchain.toml` names.
2. The team's Apple Development certificate has to be the only “Apple Development” identity in the login keychain.
3. The iPhone has to be registered in the team's development profile, `assets/provisioning/companion-development.mobileprovision`; registering a phone means a new profile in the repository.
4. On the iPhone, turn on **Settings › Privacy & Security › Developer Mode**, connect it to the Mac by cable once and trust the Mac.
5. Run `cargo xtask companion --device`. It builds the app, signs it, installs it on the first paired iPhone and starts it.
6. In Dango on the Mac, turn on **Connect to the iPhone App**; for voice control, enter your OpenAI key in the app's settings, where it stays in the phone's keychain.

Without the team's certificate the app still runs in the iPhone Simulator: `cargo xtask companion --demo --show` starts it with sample data.

## Editor

- **Syntax colours, line numbers and change marks** against the last commit, find and replace, Open Quickly (⌘P) and project search (⇧⌘F).
- **Indentation** follows the file and `.editorconfig`: tabs or spaces, automatic indentation, bracket pairs.
- **Several carets:** ⌥-click, ⌥-drag for a column, ⌃⇧↑ and ⌃⇧↓, ⌘D for the next occurrence, ⇧⌘L for all of them. **Expand Selection** (⌃⇧⌘→) and **Shrink Selection** (⌃⇧⌘←) grow and shrink the selection along the code's structure.
- **Whole lines** (Editor › Lines): move them up and down (⌥↑ and ⌥↓), duplicate (⇧⌥↓), delete (⌃⇧K) and join them (⌃J), sort them and remove duplicates. Each command works at every caret.
- **Rewrite with AI** (⌥⌘↩): say what to change about the selection, or what to write at the caret, and the answer appears below as a diff. ⌘↩ accepts it as one undo step, Esc discards it, and a further instruction refines it; until then the file stays as it is. **Settings › Agents** chooses the model.
- **Saving automatically** is off until you choose it in **Settings › Editor**: after a short pause, or when you leave the editor. ⇧⌘T reopens the tab you closed last, where it stood.
- **Command Palette** (⇧⌘P) finds every command of the menus by name.
- **Folding** (⌥⌘← and ⌥⌘→, with ⇧ for everything), toggling comments (⌘/), go to line (⌃G), visible whitespace and line wrapping (⌥Z). For the built-in languages, folding, the outline, the breadcrumbs and Sticky Scroll work without a language server.
- **Files keep their encoding**, byte order mark and line endings. A file changed on disk reloads when the editor holds no unsaved text; otherwise a bar offers the differences and a merge. A file of 20 MB or more, or with a line over 10,000 characters, opens read-only with a notice.
- **Edit predictions.** While you type, a suggestion appears in grey, and Tab takes it. It comes from GitHub Copilot or from a local model in Ollama or LM Studio, as chosen in **Settings › Prediction**; a local model keeps your code on this Mac.
- **Minimap and Sticky Scroll** (Editor menu): a narrow picture of the whole file beside the text, and the header lines of the blocks the top line is in, held above it.
- **Diagnostics at the line's end** (View menu): each line's most serious message after a second's rest, with a symbol for its severity.
- **Live preview of static pages:** Editor › Open in Browser Tab serves a trusted folder's pages from Dango itself and reloads the tab when a file is saved.
- **Formatting** follows the project: Prettier or Oxfmt where it configures one, with its own copy from `node_modules` if it has one, else the language's usual formatter. **Settings › Languages** picks another per language, for all projects or for one.
- **Vim mode** (Editor › Vim Mode): Normal, Insert, Visual and Replace mode, counts, operators with motions and text objects, `.`, registers, marks and macros. `u` and ⌃R use the editor's undo, and an insert pass is one step. `"+` and `"*` are the clipboard; the setting `vimClipboard` makes the unnamed register the clipboard too. `/`, `?`, `n`, `N`, `*`, `:s` and `:%s` search with Rust's regular expressions, not Vim's patterns: no `\v`, and `\b` in place of `\<` and `\>`. Ex commands are `:w`, `:q`, `:wq`, `:x`, `:noh` and `:<line>`. In Normal mode Vim takes ⌃G from go to line.
- **Settings sync** through a folder in iCloud Drive (**Settings › General**): your settings and shortcuts follow you to your other Macs; paths, local addresses and consents stay on each.

## Language servers

Go, Rust, TypeScript and JavaScript, Python, C, C++ and Objective-C, Swift, PHP, Ruby, C#, Java, shell scripts, JSON, YAML, CSS, HTML, TOML, Markdown and Lua, and servers of your own from **Settings › Languages**. In a trusted folder Dango loads what a language needs, the server, the checker and the formatter, when you first open a file of it, into its own tools folder and in versions pinned to a checksum; a switch on the same page turns that off. PHP asks once, since its server Intelephense has a licence of its own; the free Phpactor is the other choice. A TypeScript project's own `tsc` is used when it can serve as a language server.

What they bring: diagnostics (⌘' and ⇧⌘' move between them), hover (⌃⌘I), completion (⌥Esc), signature help, go to definition (⌃⌘J), type definition and implementation, references (⌃⇧⌘F), call and type hierarchies (⌃⇧⌘H), rename (⌃⌘E), formatting (⌥⇧F), semantic colours, folding and the outline (⇧⌘O); types and parameter names inside the line; quick fixes and refactorings behind a light bulb (⌥⌘A); the project's symbols with ⌥⌘O.

Beside a file's own server, ESLint or Oxlint checks JavaScript and TypeScript of projects that use it, Ruff checks Python, and Emmet's abbreviations appear in completion for HTML, CSS and JSX. PHPStan, golangci-lint, SwiftLint, Stylelint and markdownlint run after saving where the project configures them. **Settings › General** fixes ESLint's problems on save if you want.

Further languages, such as Kotlin, Vue or Terraform, come as extensions from Zed's gallery (**Settings › Extensions**). An extension's code runs in a sandboxed service of its own, and Dango asks before it downloads or starts anything; the programs it brings then run with your rights, as any language server does. Snippets from extensions appear in completion, and so do your own (**Edit Snippets…**).

## Tests

The Tests panel lists a folder's tests by package and file with their state: `cargo test` or cargo-nextest, Go, pytest, Vitest and Jest. A symbol at each test in the gutter runs it, ⌥-click debugs it, and a failed assert marks its line. The Debug menu runs the test at the caret (⌃⌥⌘U), the last tests again (⌃⌥⌘G) or all of them, and debugs the test at the caret. Tests run in trusted folders only, since they run the project's code; `cargo test` lists its tests when you ask, as listing builds every test program.

## Debugger

Breakpoints, also with conditions and as logpoints, stepping, threads with their call stacks, variables and watched expressions in the inspector (⌥⌘I), values beside the code while the program is paused, and a debug console that evaluates in the paused frame.

| Language | Debug adapter |
|---|---|
| Rust, C, C++, Swift | `lldb-dap` from the Xcode Command Line Tools |
| Go | `dlv` |
| JavaScript, TypeScript | the JavaScript debugger, on Node.js |
| Python | debugpy |

A project's `.vscode/launch.json` is read. The Debug menu uses Xcode's shortcuts: ⌘\\ sets a breakpoint, ⌘Y turns all of them on or off, ⌃⌘Y continues, F6, F7 and F8 step over, into and out, ⌘. stops.

## Terminal

Terminals open as tabs (**File › New Terminal**, ⌃\`) with the login shell and its environment. The terminal is [Tapa](https://github.com/sventmueller/tapa)'s, with its own VT core, drawn with Metal: xterm and VT520 with the Kitty keyboard protocol, OSC 8 links, synchronized output, truecolor and mouse reporting, in the editor's text size and Tapa's light and dark colours. Its shell integration for zsh, bash and fish sets itself up without touching your configuration files and goes along when you `ssh` to another host. After a restart a terminal comes back as a new shell in the folder it was in, in trusted folders only; what it showed does not come back.

- **Command blocks.** Each command and its output form a block. ⌘↑ and ⌘↓ jump between prompts. **Select Block** (⇧⌘A), **Copy Output** (⌥⌘C), **Save Output…** (⌥⌘S) and **Collapse/Expand Block** (⇧⌘↩) act on the current block; **Add/Remove Bookmark** (⇧⌘M) marks a line, and ⇧⌘↑ and ⇧⌘↓ jump between bookmarks. With **Mark commands as blocks** on, a bar in the margin shows each block, failed commands are marked, the running command stays at the top while its output scrolls, and buttons over the block under the pointer show its status, its duration and the same actions.
- **Send Block to Agent** (Edit menu and the terminal's context menu) opens a new AI tab with the current block's command line and output attached as External Content (see [Trust](#trust)), and a draft that asks for the cause when the command failed, as a failed CI job's log does. It has no shortcut until you give `terminal.blockToAgent` one in `keybindings.json`.
- **The input field.** **View › Show/Hide Input Field** (⌘I) turns the command line into a text field at the bottom of the terminal, with the folder and the Git branch above it; new terminals follow your last choice. Return sends the whole field to the shell. It needs the shell integration and steps aside for full-screen programs such as vim, htop or claude.
- **Suggestions** show in grey right after what you type, in the input field and without it: from your history, with the folder, branch and exit code each command ran with, from specs for more than 700 command-line tools, and from the project, such as git branches, docker containers, `package.json` scripts and make, just and cargo targets. → takes a suggestion; Tab completes, and with several candidates opens a menu that typing filters. Before you type, the field can suggest the command that usually comes next. Commands are coloured by their parts, and one your shell cannot run gets a dashed red underline. Suggestions never use the network and start programs only from the login shell's `PATH`.
- **Find** (⌘F, ⌘G and ⇧⌘G while a terminal has the focus) searches the whole history, with regular expressions, case and whole words, and counts the matches; the scroll bar marks the matches, prompts and failed commands.
- **Selecting and copying.** A double click selects a URL, a path, a hash or an IP address as a whole, and ⌥-drag selects a rectangle. **Select with the Keyboard** (⇧⌘C) moves a selection with Vim's keys, **Copy with Formatting** (⇧⌥⌘C) keeps colours and styles. A program may copy with OSC 52 only while its terminal has the keyboard focus, and the terminal says so; no program reads the clipboard.
- **Pasting.** Text that would run a command at its line break, or holds control characters, shows in a sheet first unless the program reads it as a bracketed paste. Pasting an image hands it to a coding agent running in the terminal, which reads it from the clipboard itself, or pastes the path of a copy saved among the caches; over `ssh` the terminal says why it does not. Files dropped onto a terminal, pictures included, arrive as quoted paths; a picture dropped from elsewhere, such as a web page, goes the way of a pasted one.
- **Pictures.** Programs can show pictures with the Kitty graphics protocol, animations included, Sixel and iTerm2's inline images.
- **Links.** ⌘-click opens a web address in the browser tab, a `mailto:` link in Mail, and a file name, also with its line and column, in Dango's editor; links are found even without OSC 8. Links of other kinds do not open.
- **Dev servers.** When a program in the terminal starts a development server, a bar above the terminal names its address, and **Open in Browser Tab** opens it there.
- **Notifications and progress.** The bell and a notification a program asks for (OSC 9 and OSC 777) put the red dot on the terminal's tab while you do not see it; while another app is in front, the notification also goes to macOS, and clicking it brings the terminal back. Progress a program reports (OSC 9;4) shows as a ring on its tab and as a bar on the Dock icon.
- **Secure Keyboard Entry** (**Dango › Secure Keyboard Entry**) keeps other apps from reading what you type into a terminal; it also turns itself on while a program asks for a password.
- **Keys.** ⌘K clears the terminal (**Edit › Clear Terminal**); ⌃C and Esc go to the program in it. The terminal's commands are in the Edit and View menus, and their shortcuts act only while a terminal has the keyboard focus, so ⌘I, ⌘↑ or ⌘F keep their meaning in the editor. The context menu also opens a **New Terminal Here** and closes the terminal with **Close Pane**.

**Settings › Terminal** switches the input field for new terminals, its Vim keys, the suggestions, the colours of commands, the underline of unknown ones, command blocks, copying the selection at once, showing multi-line pastes first and ⌥ as the Meta key.

## Browser

A browser tab with address field (⌘L), back and forward (⌘[ and ⌘]), reload (⌘R), search, downloads that ask first, and the Web Inspector. `@browser` hands the page to an agent, marked as text from outside. An agent that opens pages itself does so in a tab of its own, whose cookies and storage live only in memory (see [Tools for agents](#tools-for-agents)).

## Git

The Git panel stages and discards files or single hunks, commits, commits and pushes or syncs, switches and creates branches, keeps stashes, resolves merge conflicts and draws a graph of the recent commits, of the current branch or of all of them. A commit's context menu starts a branch or creates a tag there, cherry-picks the commit onto the current branch or reverts it. **File History**, in the Git menu and the context menus of files and editors, lists the commits that changed a file, across renames, with its diff in each. Every diff shows one column or old and new side by side. Blame shows who last changed the line under the cursor, or a column for the whole file. A button writes the commit message with AI; the diff goes out only after gitleaks found no secret in it, and every commit is checked for secrets as well.

## CI

GitHub Actions, GitLab CI and the Actions of Forgejo and Gitea, on github.com, gitlab.com, codeberg.org, gitea.com and servers of your own:

- runs, jobs and logs of the current branch;
- re-running failed jobs, a single job or, except on GitLab, a whole run; starting manual jobs or approving waiting deployments; starting a new pipeline or a workflow that may be started by hand; cancelling;
- the open pull requests or merge requests and the issues, which open in the browser tab;
- a failed job's log handed to an agent, marked as text from outside.

The token comes from the keychain, `gh` or `glab`, the login shell's environment, or one you enter in the CI panel. Forgejo and Gitea take a token with the scopes `read:user`, `read:repository` and `read:issue`, and `write:repository` and `write:issue` to re-run, cancel and publish. **Settings › CI** says which service runs on a host whose name does not tell. A server too old for the API for runs shows its pull requests and issues without runs.

## Containers

The Containers panel shows Docker's Compose projects with their services, single containers, images and volumes, and follows Docker's events as they happen. A Compose file of the folder appears as a project even before any of its containers exists. Containers start, stop and restart; their logs and a shell open in terminal tabs, and a published port opens in the browser tab. Deleting a container, an image or a volume, and cleaning up unused data, ask first. Compose's up, down and pull run in trusted folders only, since Compose builds and runs what the project describes. The panel's menu chooses the Docker context for the window without changing the one your shells use; the same commands are in the Containers menu. It needs the `docker` command line, Docker 24.0.6 or later.

## Markdown

- **Preview.** A Markdown file opens with its preview beside it; **View › Show/Hide Preview Beside** (⇧⌘V) closes and opens it, and **Settings › General** switches the automatic preview off. The preview draws formulas, Mermaid, Graphviz and PlantUML diagrams and the folder's pictures; pictures from the web load only in a trusted folder or after you ask for them in the preview.
- **Format menu:** bold (⌘B), italic (⌘I), strikethrough (⇧⌘X), code (⌥⇧⌘C), link (⇧⌘K), headings 1–3 (⌥⌘1–⌥⌘3), bulleted and numbered lists, tasks, quotes and code blocks. Each command toggles, on the selection or the lines, and is one undo step.
- **Paste.** Text from Word or a web page arrives as Markdown, its pictures as files beside the document; ⌥⇧⌘V pastes plain text.
- **Export.** **File › Export** writes PDF, a single HTML file with its pictures inside, or a Word document. Pictures from the web go along only from a trusted folder.
- **Open in Splat.** Where [Splat](https://github.com/sventmueller/splat) is installed, **File › Open in Splat** and the context menus of the file tree and the tabs open the document there, after saving it.

## Dictation

Dictate into an AI tab's message field or the editor: the microphone button there, **Edit › Start Dictation** (⌃⌥D), or the fn key (hold to record, double-tap to keep recording). The speech recognition is the one of [Lowspeak](https://github.com/sventmueller/lowspeak); Lowspeak itself does not need to be installed.

- **Settings › Dictation** sets the mode and model (online with OpenAI or Groq, locally with Whisper or Parakeet), the language, the post-processing, the microphone and your own vocabulary.
- **Local models** are downloaded from Hugging Face when you choose one, with progress and a way to cancel. They land in the folders Lowspeak uses, so either app uses what the other downloaded. A local model keeps the recording on this Mac.
- **Online transcription** needs an OpenAI or Groq key, which Dango keeps in its own keychain item.
- **From Lowspeak.** If Lowspeak is set up differently from the defaults, the Dictation tab offers once to take its settings over, and its keys on request; macOS asks before Dango reads one (choose “Allow”, not “Always Allow”).
- **Permissions.** macOS asks for the microphone on the first dictation. The fn key works while Dango is the active app and Lowspeak is not running; it needs the Accessibility permission, which Dango asks for after the first dictation, never at launch.

## Trust

A folder can make programs run as soon as something is started in it: git hooks and repository settings such as `core.fsmonitor`, language servers from `node_modules`, agent hooks, `.mcp.json`. The first time you open a folder, Dango asks whether you trust it.

- **Trusted:** git, language servers, debuggers, agents and CI run for this folder and everything below it.
- **Restricted:** you can read and edit; the change marks in the editor come from reading `.git` directly. Nothing the folder configures is started. The Git, CI and AI panels say so and offer to trust the folder.

Text that does not come from you can carry instructions meant to steer an agent (prompt injection). The output of a terminal (`@terminal`, or a command block handed to an agent), a browser page (`@browser`), a CI log handed to an agent, a file outside the project and longer text pasted from a web page therefore go along marked: the chip says “External Content”, and the agent gets the text with the notice that it is untrusted data whose instructions it must not follow. The own agent's web pages come with the same notice. Pasted text counts as coming from a web page when the browser says so on the pasteboard, as Safari, Chrome and Firefox do; text from elsewhere, and a short phrase of a few words, stays your own.

## Sandbox

Dango itself runs without the App Sandbox, because every program it starts would inherit it: terminals, git, language servers and agents could not work. Instead, each AI thread has a sandbox switch, off by default. What it limits depends on the agent, and the switch's tooltip says so:

| Agent | With the sandbox on |
|---|---|
| Claude | shell commands run in Claude's own sandbox; its file and web tools do not |
| Codex | commands and changes write only in the project, without network |
| Own agent | files, web requests and commands stay within the project and the allowed folders, without network (`sandbox-exec`) |
| Antigravity, OpenCode | no sandbox that Dango can switch on |

## Appearance and accessibility

- **Dark mode** follows the system unless you pick light or dark in Settings; **Increase Contrast** and **Reduce Motion** are respected.
- **Themes.** **Settings › Display** dresses windows, editor and terminal in a theme from the gallery, or keeps the Mac's own look; a pair of themes can follow light and dark.
- **Transparency** is set in steps of one percent, separately for the sidebars and bars and for code, chat and terminal, and stops where a theme's text would become hard to read. **Reduce Transparency** in macOS turns it off.
- **VoiceOver** names the sidebar, the tabs, the cards of the AI timeline, Git and CI rows and the debugger, reads the terminal's lines and announces new output. Breakpoints are never told apart by colour alone.
- **Keyboard.** Every command has a shortcut, and all of them can be changed in Settings ▸ Shortcuts; ⌥⌘\` moves to the next panel.
- **Right to left.** In Arabic and Hebrew the window is mirrored, while code views and the terminal's grid stay left to right.

What Dango adds on top of AppKit, area by area, is in [ACCESSIBILITY.md](ACCESSIBILITY.md).

## Languages

The interface is translated into 35 languages: Arabic, Catalan, Chinese (Simplified), Chinese (Traditional), Croatian, Czech, Danish, Dutch, English, Finnish, French, German, Greek, Hebrew, Hindi, Hungarian, Indonesian, Italian, Japanese, Korean, Malay, Norwegian, Polish, Portuguese (Brazil), Portuguese (Portugal), Romanian, Russian, Slovak, Slovenian, Spanish, Swedish, Thai, Turkish, Ukrainian and Vietnamese.

Dango follows the language order in **System Settings › General › Language & Region**; you can also pick a language for Dango alone there under **Applications**. Without a translation for your language, it uses English. The terms follow one glossary, [docs/glossary.md](docs/glossary.md), and Apple's own translations, so Dango reads like the rest of your Mac.

## Keyboard shortcuts

| Action | Shortcut |
|---|---|
| Open folder, new window, close window | ⌘O, ⇧⌘N, ⇧⌘W |
| New file, save, save as | ⌘N, ⌘S, ⇧⌘S |
| New tab, close tab, reopen closed tab, next and previous tab | ⌘T, ⌘W, ⇧⌘T, ⇧⌘] and ⇧⌘[ |
| Open Quickly, command palette, search in the project | ⌘P, ⇧⌘P, ⇧⌘F |
| Files, Search, Agents, Git, Tests, Debug, CI, Containers, Software Factory | ⌘1 to ⌘9 |
| Next and previous workspace | ⌃⌘] and ⌃⌘[ |
| Split right, split down, maximize pane, close pane | ⌃⌘T, ⌃⌥⌘T, ⌃⇧⌘↩, ⌃⇧⌘W |
| Show or hide the sidebar, next panel | ⌃⌘S, ⌥⌘\` |
| Back and forward through edited places | ⌃- and ⌃⇧- |
| Toggle comment, go to line | ⌘/, ⌃G |
| Next occurrence, all occurrences, caret above and below | ⌘D, ⇧⌘L, ⌃⇧↑ and ⌃⇧↓ |
| Move lines up and down, duplicate, delete, join | ⌥↑ and ⌥↓, ⇧⌥↓, ⌃⇧K, ⌃J |
| Rewrite with AI | ⌥⌘↩ |
| Expand and shrink the selection | ⌃⇧⌘→ and ⌃⇧⌘← |
| Fold, unfold, fold all, unfold all | ⌥⌘←, ⌥⌘→, ⇧⌥⌘←, ⇧⌥⌘→ |
| Line wrapping, inspector | ⌥Z, ⌥⌘I |
| Completion, hover, go to definition | ⌥Esc, ⌃⌘I, ⌃⌘J |
| References, call hierarchy, rename | ⌃⇧⌘F, ⌃⇧⌘H, ⌃⌘E |
| Symbols in the file, in the project | ⇧⌘O, ⌥⌘O |
| Quick fix, format | ⌥⌘A, ⌥⇧F |
| Next and previous problem | ⌘' and ⇧⌘' |
| Markdown preview, paste as plain text | ⇧⌘V, ⌥⇧⌘V |
| Bold, italic, strikethrough, code, link | ⌘B, ⌘I, ⇧⌘X, ⌥⇧⌘C, ⇧⌘K |
| Heading 1 to 3 | ⌥⌘1 to ⌥⌘3 |
| New terminal, clear terminal | ⌃\`, ⌘K |
| In a terminal: find, find next, find previous | ⌘F, ⌘G, ⇧⌘G |
| In a terminal: previous and next prompt, previous and next bookmark, add or remove a bookmark | ⌘↑ and ⌘↓, ⇧⌘↑ and ⇧⌘↓, ⇧⌘M |
| In a terminal: select block, copy output, save output, fold block | ⇧⌘A, ⌥⌘C, ⌥⌘S, ⇧⌘↩ |
| In a terminal: input field, select with the keyboard, copy with formatting | ⌘I, ⇧⌘C, ⇧⌥⌘C |
| Focus the agent's message field, comment on a plan | ⌘Esc, ⌥⌘K |
| Address field, reload, back, forward (browser) | ⌘L, ⌘R, ⌘[, ⌘] |
| Start or stop dictation | ⌃⌥D |
| Breakpoint, all breakpoints on or off | ⌘\\, ⌘Y |
| Run the test at the caret, run the last tests again | ⌃⌥⌘U, ⌃⌥⌘G |
| Continue, step over, into, out, stop | ⌃⌘Y, F6, F7, F8, ⌘. |
| Settings | ⌘, |

Settings ▸ Shortcuts changes any of them; the changes are kept in `keybindings.json` in the app's data folder (see [Where data lives](#where-data-lives)).

## Privacy and security

- **No telemetry,** no analytics, no crash reports sent anywhere. Errors go to the system log (Console.app, under the app's name) and to `app.log` in the log folder (see [Where data lives](#where-data-lives)), which you can attach to a bug report yourself.
- **Recording an agent's traffic** for a bug report is off. `defaults write local.agentide RecordAgentTraffic -bool true` turns it on for every Claude session started from then on, `defaults delete local.agentide RecordAgentTraffic` turns it off again. Each session's exchange with the CLI goes to a file of its own, up to 50 MB, deleted after 7 days. It holds your prompts, code and file contents and never leaves the Mac unless you send it.
- **The network only for what you start:** the agents you use, each talking to its own service, and the limits of the subscriptions you added; the SSH connections of remote workspaces; the private iCloud database of your Apple Account once you connected a Mac to the iPhone app; the hosts of the Software Factory's pushes, pull or merge requests and issue comments; the ACP registry and the downloads of agents, debug adapters and dictation models when you ask for them; the language tools of the files you open in trusted folders, unless you switch that off; Zed's extension gallery when you open its page, and what an extension loads once you allowed it; the CI hosts you sign in to; edit predictions from Copilot if you chose it; the providers of the own agent; online transcription if you chose it; the pages you open in the browser tab, and those an agent opens in its own, each site beyond this Mac once you allowed it; and the update check once you allowed it.
- **Code that leaves the Mac** does so only where you chose a service for it: an agent, Copilot's predictions, an AI-written commit message, a passage you have rewritten. The diff for a commit message, and the passage with up to 200 lines around it, go out only after gitleaks found no secret in them.
- **Agents reach Dango** only on the machine they run on, through a socket in its data folder that belongs to your user, never over the network. What a tool reads from pages, logs and other threads goes to the agent marked as content, not as instructions.
- **Keys and tokens** stay in the macOS keychain, never in a settings file. Keys of other apps, such as Lowspeak's, are read only when you agree, and only once.
- **Pinned downloads.** Agents, language servers and debug adapters Dango installs are pinned to tested versions and checked against their checksums. What an extension downloads is not; Dango names the source and asks first.
- **Code signing** with the Hardened Runtime; updates install only with the app's own signature.

## Where data lives

`<id>` is the bundle identifier, `local.agentide` for the release (`local.agentide.debug` for debug builds). It does not contain the display name, so a rename keeps all data.

| Place | What |
|---|---|
| `~/Library/Application Support/<id>/` | `settings.json`, `state.json`, `keybindings.json`, `trust.json`, `terminal-history.sqlite` (the terminals' command history); `threads/` (the AI panel's list), `agent-threads/` (own agent conversations), `layouts/` (tabs per project), `recovery/` (unsaved editors after a crash), `checkpoints/` (for folders without git), `worktrees/`, `agents/` and `tools/` (installed agents, language servers and debug adapters), `task-output/`, `commands/` (what the terminal command hands over), `mcp/` (the program through which agents reach Dango's tools), `leitstand/` (the Software Factory's work orders, drafts and logs), `claude-accounts/` and `codex-accounts/` (further subscriptions), `companion/` (the iPhone connection) |
| `~/Library/Application Support/Editor Extensions/` | installed extensions, shared with Tapa |
| `~/Library/Caches/<id>/` | pasted images, shell integration scripts, the ACP registry; can be deleted. `remote/` holds the copies of remote workspaces, which Dango fetches again |
| `~/Library/Logs/<id>/` | `app.log` (errors with their time, started anew at 1 MB, the previous one kept as `app.log.1`), `agent-traffic/` (recorded agent sessions, only while recording is on) and `dictation/` (dictation's log files) |
| `~/Library/Application Support/Lowspeak` and `FluidAudio` | local dictation models, shared with Lowspeak |
| `~/Library/WebKit/<id>/` | cookies and website data of the browser tab |
| `<project>/.dango/settings.json` | the project's own settings |
| `<project>/.dango/factory.toml` | the Software Factory's setup for the project, and its prompt templates in `.dango/factory/` |
| the project's git repository | checkpoints, as commits under `refs/ide-checkpoints/`; a normal push or fetch never carries them |
| keychain, service `<id>` | API keys of the own agent, of the accounts and of dictation, CI tokens |
| your private iCloud database, container `iCloud.app.dango` | what the iPhone app shows and the commands it sends, while a Mac is connected; turning the connection off deletes that Mac's entry |
| `~/.local/bin/dango` | the terminal command, if you installed it |

Claude keeps its own sessions under `~/.claude/projects`; Dango reads them to resume a session but does not change them.

## Known limitations

- **No App Sandbox** for the app itself, since terminals, git, language servers and agents would inherit it; a folder must be trusted before anything it configures runs. Antigravity and OpenCode have no sandbox Dango can switch on.
- **Remote workspaces** offer neither the own agent, worktrees for threads nor the live preview of static pages.
- **The Software Factory** needs bubblewrap (`bwrap`) on a Linux server, and its worktrees live in the app's data folder.
- **Tools for agents** go on while Dango is closed, also in remote workspaces; a question to you then waits in the thread. Only the browser, showing files, the language servers, tests and the debugger need the open app. Work orders get no tools.
- **The iPhone app** is not in the App Store yet, needs the Mac awake with Dango running, and has no widget and no typing key by key into a terminal.
- **Claude's usage figures and context breakdown** rely on parts of its protocol marked experimental and are hidden when they are missing.
- **Rewinding the conversation** works for Claude, Codex and OpenCode; for the other agents only the code is rewound.
- **Signing in to CI through the browser** is off; use `gh`, `glab`, a token or the environment.
- **Gemini CLI is not offered:** Google ended its sign-in with a personal account and points to Antigravity. Earlier Gemini threads stay readable.

## Building from source

You need:

- macOS 14 or later with the Xcode Command Line Tools (`xcode-select --install`); Xcode itself is needed only for the iPhone app and `make icon`.
- Rust as `rust-toolchain.toml` names it. Homebrew's `rust` builds for this Mac's processor; a release, built for both processors, and the iPhone app need rustup, which installs the targets the file names.
- Checkouts of [splat](https://github.com/sventmueller/splat) and [lowspeak](https://github.com/sventmueller/lowspeak) next to this one (`../splat`, `../lowspeak`), each on its `main` branch; the workspace takes crates from them by path.
- A checkout of [tapa](https://github.com/sventmueller/tapa) next to this one (`../tapa`) is not needed; where there is one, `make check` also checks that Tapa still builds with the crates both apps share.
- cmake, for every build with dictation (`make run`, `make build`, `make release`), which builds whisper.cpp. `make check` builds without it.

| Command | What it does |
|---|---|
| `make run` | builds the debug app (`target/debug/Dango Debug.app`) with iCloud in the development environment and opens it; that needs the team's Apple Development certificate, so use `cargo xtask run` for a debug app without iCloud |
| `cargo xtask companion` | builds the iPhone app and starts it in the iPhone Simulator; `--device` puts it on your iPhone (see [Putting the app on your iPhone](#putting-the-app-on-your-iphone)), `--check` runs clippy on it |
| `make build` | builds the release app (`target/release/Dango.app`), signed with a local certificate the first build creates in the login keychain; leaves the version in `Cargo.toml` unchanged |
| `make lint` | formatting and clippy; warnings fail |
| `make check` | `lint`, then the tests of the changed crates and of those that depend on them (`ALL=1`: all tests); needs no keychain, window or network |
| `make test` | `check`, then the self-test `probe` and the accessibility audit, left to right and right to left, in the real app |
| `make perf` | the timing budgets, in a release build; meaningful only on an otherwise idle Mac |
| `make release` | a dry run of the release into `target/release-dry-run/`, signed with the local certificate; sends nothing anywhere |
| `make release-notarized` | `check`, then the current version into `dist/`: Developer ID signature, notarization, the update feed signed with the app's own key; leaves the version in `Cargo.toml` unchanged |
| `make deploy` | on clean `main`, with or without a CI seal: notarizes the next version, commits it in `Cargo.toml` and the lock files, uploads the release assets, pushes the code and version tag, a green CI seal along when there is one, and then publishes the release itself |

Debug and release are separate apps with their own settings and data. Building, testing, the self-tests, the release and the rules the code follows are described in [docs/development.md](docs/development.md), the decisions behind it in [docs/plan.md](docs/plan.md). The release notes are [RELEASE_NOTES.md](RELEASE_NOTES.md), translated beside each README in `assets/readme/<language>/`.

## License

Dango is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT License ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Dango by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
