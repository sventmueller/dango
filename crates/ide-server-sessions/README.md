# ide-server-sessions

The app's side of the agent sessions that run in servers, without a window (docs/phase-34.md, E510): a session whose launch can cross starts in the app's server or in that of a remote workspace's machine, and the app keeps a mirror of it, from which the tabs read. Every call goes off the main thread on the session's lane, in the order the tab made it. After a connection came back each session is joined again with a whole snapshot; one that sleeps in its server stays asleep while no tab needs it. `tabs` holds what the app keeps of the servers' lists of tabs, and what a new list asks of its windows.

The app hands itself along as the trait `Host`; work that answers later finds it again through a `Back` and names tabs and sessions by their ids. With the feature `testing` there are a host without an app and a served hub.

```mermaid
flowchart LR
    tab["agent tab"] -->|"reach::Sessions"| routed["routed: here, the app's server or a machine's"]
    routed --> served["served: reads from the mirror, calls on the lane"]
    served --> lane["lane, one per session"]
    lane -->|"Way"| server["ide-server"]
    server -->|"news"| read["read, rejoin"]
    read --> mirror["mirror"]
    mirror --> served
    read -->|"Host: ids"| tab
    health["health: the heartbeat"] --> server
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
