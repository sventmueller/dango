# ide-leitstand-wire

The Leitstand over the server's socket (docs/phase-22.md, stage 4, E289): `Call` is what a client asks of the factory that runs in the server, `Event` what the server tells its clients, `Ask` what it asks a Mac client back (R126), and `Kept` how a client keeps an answer between reads (E460). The types stay readable both ways: a new field is optional and left out while it holds nothing. `ide_leitstand::wire::Served` answers the calls next to the runtime.

```mermaid
flowchart LR
    client["ide-factory-client"] -->|Call| served["ide_leitstand::wire::Served, in the server"]
    served -->|"answer, kept as Kept says"| client
    served -->|Event| client
    served -->|Ask| mac["a Mac client"]
```
