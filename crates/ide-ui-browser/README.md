# ide-ui-browser

The browser tab (E17): a `WKWebView` below a navigation row, which also previews a project's dev server (I7). Every tab shares WebKit's default website data store; pages get no way into the app, open local files only inside the workspace and other apps' schemes never. Pop-ups open as tabs, downloads ask where to save and are marked as coming from the web, HTTP logins and certificates accepted for a development server live in memory until the app quits. A tab restored behind others builds its web view only once it first shows. The crate knows a workspace only by its id: the app adds, selects and closes the tabs and holds the browser's `State` through `Host` (E99), which also names the search engine, the tab's shortcuts and the `Limits` of file pages and downloads (E204): by default a file page reads only the folder it sits in, runs no JavaScript in a workspace the user does not trust, only web pages and HTML files open in another app, and a tab has one save panel open at most.

A coding agent browses in a tab of its own (E583, [`agent`](src/agent.rs)), which the app adds beside the user's tabs through `Host::add_agent_tab`. Its cookies and storage live in memory with the tab, and it gets no login, download, window, panel, camera or microphone. The app is asked for the site of every page the main frame moves to, redirects, forms and the history included, and again before each call that touches the page. The agent reads the page as text with numbered elements, clicks, types, scrolls, takes a picture and reads the console; each call answers exactly once, with a `Fault` whose text says what to do next.

```mermaid
flowchart LR
    app["app: link, menu, restored layout"] -->|"open_tab(mtm, workspace, url)"| resolve["ide_browser::address::resolve"]
    resolve -->|"tab with that key open"| revisit["select_tab, revisit: reload a local server"]
    resolve -->|"new"| view["BrowserView"]
    view -->|"Tabs::add_tab"| app
    view --> web["WKWebView"]
    web -->|"decide_action"| policy{"web page, file of the workspace?"}
    policy -->|"no"| failure["native failure page"]
    policy -->|"file beyond the page's folder (Limits)"| reload["load_file: read access to its own folder"]
    policy -->|"untrusted workspace, file page (Limits)"| nojs["allowsContentJavaScript = false"]
    policy -->|"⌘-click, target=_blank"| view
    policy -->|"download"| downloads["Downloads: save panel, quarantine"]
    web -->|"server trust"| trust["trust: refused, accepted by the user"]
    web -->|"alert, confirm, prompt, HTTP login"| dialogs["dialogs: sheets naming the site"]
    view -->|"key button"| autofill["autofill: login into the main frame"]
    app -->|"agent::open, read, click, …"| agent["AgentView: a store of its own"]
    agent -->|"each site, on every way there"| allow["Allow: the app asks the user"]
    agent -->|"scripts in a world of their own"| page["read.js, act.js, scroll.js"]
```

The API is documented in [`src/lib.rs`](src/lib.rs).
