# ide-oauth

What every sign-in through the browser shares: random states and PKCE, the address of the return on this Mac, and the loopback listener that takes it. It knows no service; `ide-ci` signs in to GitHub and GitLab with it, `ide-connectors` to the services of agents.

```mermaid
flowchart LR
    caller["ide-ci, ide-connectors"] -->|"state, PKCE, redirect address"| browser["browser"]
    browser -->|"code"| listener["callback on 127.0.0.1"]
    listener -->|"Returned or Halt"| caller
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
