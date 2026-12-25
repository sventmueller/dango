# ide-extension-host

The app's side of extensions (E548, E549, E551, E554), without AppKit: starts the service that runs their code, watches it, decides what an extension may do, and does it.

```mermaid
flowchart TB
    ui["the app: implements App, reads Update"] --> extensions["Extensions: servers, settings, labels, rights"]
    ui --> highlighter["Highlighter: documents, visible range, edits"]
    extensions --> service["Service: starts on demand, backs off after a crash"]
    highlighter --> service
    service --> link["Link: one run of the service; ends it over time, memory or idle"]
    link <-->|"ide-extension-wire"| process(["ide-extension-service"])
    link -->|"HostCall"| calls["calls: files, downloads, GitHub, npm, commands"]
    calls -->|"no decision yet: App::ask, waits"| ui
    calls --> rights[("Rights: one file, outside the store")]
```

- A call without a right waits until `Extensions::decide` or `dismiss`; all open questions of an extension come as one request. A refusal reaches the extension as a readable error.
- Nothing runs for a folder that is not trusted or lies on another machine (`App::access`, E22, E553).
- Everything here blocks: call it from a worker thread. `Highlighter` alone takes edits on the main thread and answers on its own.
- `XpcStarter` starts the service of the bundle, `ProcessStarter` a program by its path, without the sandbox, for tests and development.
