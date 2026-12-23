# ide-wire-types

The messages of the client and the server as types: calls, replies and events, the handshake with its limits and capabilities, refusals, the frames of a terminal, and `Exchange`, which sends one call at a time over a stream and waits for its answer. It needs no more of a system than the standard library, so the server, the Mac, Linux and the iPhone read and write the same (docs/phase-34.md, E511). How to speak the protocol stands in [`../ide-wire/README.md`](../ide-wire/README.md).

```mermaid
flowchart LR
    types["ide-wire-types"] --> wire["ide-wire: the local socket and who may reach it"]
    wire --> server["ide-server, ide-server-client: the server, the Mac, Linux"]
    types --> phone["ide-companion-ios: the direct way over TLS"]
```

The goldens in `tests/golden/` are the contract of the format; the README of `ide-wire` says when they may change.
