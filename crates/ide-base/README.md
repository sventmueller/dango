# ide-base

What messages and kept files are made of without an operating system behind them: JSON forms other versions and programs read (`json`, `image_text`), values a newer version added (`unknown`), the `Content-Length` frames of streams (`framing`) and who made a change (`actor`). It needs serde and the standard library alone, so every program builds it, the one on the iPhone too. `ide-core`, `ide-process` and `ide-thread` hand modules of it on under their own names, so a crate that has one of those needs no dependency on this one for them; `image_text` is taken from here.

```mermaid
flowchart LR
    base["ide-base"] --> core["ide-core: json, unknown"]
    base --> pictures["ide-thread, ide-agent-host: image_text"]
    base --> process["ide-process: framing"]
    base --> thread["ide-thread: actor"]
    base --> types["ide-wire-types"]
    base --> net["ide-wire-net"]
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
