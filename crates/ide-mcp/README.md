# ide-mcp

The app as a tool server for coding agents over the Model Context Protocol (docs/phase-40.md, E578–E585): which tools it offers, what an agent may do without the user, the program every agent starts as its server, and how that program is registered with the agents installed on this Mac. The server carries the tools out (`tools` in `ide-server`) and hands on to a connected app what needs a window; this crate has none. The words of the code tools are in `code`, since the app and the server both answer them.

```mermaid
flowchart LR
    agent["agent"] -->|"MCP over stdio"| program["ide-mcp: protocol"]
    program -->|"link: one JSON line per message"| server["server: carries out"]
    server -->|"wire: add-on tools"| app["app: browser, editor, language servers"]
    catalog["catalog"] --> program
    catalog --> server
    policy["policy: free, once, every time"] --> server
    harness["harness: mcp add, mcp remove"] --> app
    place["place: where the app is, who is switched off"] --> program
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
