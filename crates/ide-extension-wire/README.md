# ide-extension-wire

What the app and the service that runs extensions say to each other (E548): messages, frames, limits and the hand-over of the socket through XPC. Neither side trusts the other's bytes; a frame that is too long, cut off or not understood ends the connection. `VERSION` rises with every change to a message, since both sides come from one bundle and speak only their own version. The fuzz target is `extension_messages` (docs/development.md).

```mermaid
flowchart LR
    app(["the app: ide-extension-host"]) -->|"xpc: one end of a socket pair"| service(["ide-extension-service"])
    app -->|"ToService: Hello, Call, answers to HostCall"| frame["Frame: lengths, JSON head, bytes; checked against limits"]
    frame --> service
    service -->|"ToApp: Done, HostCall"| back["Frame, checked the same way"]
    back --> app
    frame -->|"too long, cut off, not understood"| closed["WireError: the connection ends"]
    back --> closed
```

- `frame`: two lengths, the JSON of the head, the bytes beside it.
- `message`, `host`, `files`: the app's calls and the service's answers; what an extension asks of the app; its work with files.
- `limits`: every limit of both sides, in one place.
- `spans`: coloured pieces of a text, checked when they are unpacked.
- `xpc` (macOS): starts the service, hands it one end of a socket pair, and tells launchd while there is work.
