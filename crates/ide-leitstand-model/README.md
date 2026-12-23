# ide-leitstand-model

What the Leitstand's views show, decided without AppKit (E98): `ide_factory`'s models put into rows, lines and words of the user's language, and what each view lets the user do. The runtime `ide-leitstand` fills these types, `ide-leitstand-wire` carries them to a client, and the views of `ide-ui-factory` only show them. `faults` puts the errors of git, the file system and the forge into the log's `ide_factory::fault::Fault` and back into words when they are shown (E519).

```mermaid
flowchart LR
    factory["ide-factory: orders, log, faults"] --> model["ide-leitstand-model: rows, lines, words"]
    runtime["ide-leitstand"] -->|fills| model
    model -->|carried by| wire["ide-leitstand-wire"]
    model -->|shown by| views["ide-ui-factory"]
```
