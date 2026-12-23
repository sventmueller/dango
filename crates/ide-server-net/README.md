# ide-server-net

The server's network listener (docs/phase-22.md, E293): TLS on the loopback, for ssh tunnels, and on the tailnet, never on every address; it runs only while a device is paired or a pairing code is open, and every connection proves a paired device's key before it reaches the hub. Beside it the client's side of a remote server (`dial`) and the devices a Mac asks for on an iPhone's behalf (`grant`).

```mermaid
flowchart LR
    device["paired device"] -->|"TLS, loopback or tailnet"| listen["listener"]
    listen -->|"seat"| slots["slots"]
    slots -->|"proves the device key"| devices[("devices")]
    devices -->|"admitted"| hub["hub"]
    mac["Mac"] -->|"remote server"| dial["dial"]
    mac -->|"for an iPhone"| grant["grant"] --> devices
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
