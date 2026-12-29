# ide-server-net

The server's network listener (docs/phase-22.md, E293): TLS on the loopback, for ssh tunnels, and on the tailnet, never on every address; it runs only while a device is paired, a pairing code is open or another server is connected or invited, and every connection proves the key of a paired device or a connected server before it reaches the hub. Beside it the client's side of a remote server (`dial`), the devices a Mac asks for on an iPhone's behalf (`grant`), and the other servers this one is connected with (docs/phase-44.md, E634): their list (`directory`) is a file of its own that no device's opening looks into, and both ways between two servers go over the tailnet alone (`servers`).

```mermaid
flowchart LR
    device["paired device"] -->|"TLS, loopback or tailnet"| listen["listener"]
    listen -->|"seat"| slots["slots"]
    slots -->|"proves the device key"| devices[("devices")]
    devices -->|"admitted"| hub["hub"]
    other["other server"] <-->|"TLS, tailnet"| listen
    slots -->|"proves the server key"| directory[("directory")] -->|"apart from the clients"| hub
    mac["Mac"] -->|"remote server"| dial["dial"]
    mac -->|"for an iPhone"| grant["grant"] --> devices
```

The API is documented in [`src/lib.rs`](src/lib.rs) and its modules.
