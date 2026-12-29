# ide-peering

Servers that know each other (docs/phase-44.md, E634–E636, E638), as far as it goes without a network and without a window: the messages of the add-on `servers` and what one server allows another.

The add-on has two sides that share nothing but the name. `wire::Call` is what the user's own app asks its server: which servers it knows, an invitation to hand to another one, connecting, allowing and disconnecting. `wire::Ask` is all that a connected server can ask; it goes over a connection of its own that takes no other message of the protocol.

```mermaid
flowchart LR
    app["app"] -->|"wire::Call"| a["server A"]
    app -->|"wire::Call"| b["server B"]
    a -->|"wire::Ask"| b
    b -->|"wire::Ask"| a
    b --> rights["rights::projects"]
```

The server asked decides by the grants in its own list: what they do not name is refused. What an ask says of who is behind it is a claim, which can only take rights away.
