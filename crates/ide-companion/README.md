# ide-companion

What the iPhone companion app shows of the workspaces open on the user's Macs and the sessions in them: terminals, agent threads and Software Factory orders, grouped by Mac and by kind. Each Mac publishes a `Snapshot` as one CloudKit record of type `Mac`, the app reads them all as `Snapshots`; `Demo` stands in for pictures and tests. It knows no UIKit, so its tests run on the Mac. Every server has a prefix of its own and a target `<prefix>-server`, so the app reaches an empty one too; it makes, removes and trusts workspaces there through `Action`s, offering only what the snapshot lists in `can` (docs/phase-25.md, E386).

```mermaid
flowchart LR
    mac["Dango: Snapshot per Mac"] -->|"CloudKit record Mac"| source[["Source: Snapshots or Demo"]] -->|"workspaces()"| macs["macs(): one group per Mac"]
    source -->|"sessions(workspace)"| sections["sections(): Terminal, Agents, Orders"]
    macs --> ios["ide-companion-ios: workspace list"]
    sections --> ios2["ide-companion-ios: sessions list"]
    colour["agent_colour()"] --> ios2
```

The API is documented in [`src/lib.rs`](src/lib.rs).
