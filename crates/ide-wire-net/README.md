# ide-wire-net

The network leg of the server protocol (docs/phase-22.md, E292, E293), for clients reaching a server over Tailscale or an ssh tunnel instead of the local socket. TLS 1.3 through rustls with ring, so it builds for Linux and the iPhone; the server's self-signed certificate is pinned by its SHA-256 fingerprint. A device pairs once with the six-digit code the server shows: both sides run SPAKE2 with it, bound to the TLS session's exporter, so the code never crosses the wire, and they come out with a 256-bit device key. Every later connection proves that key in its first frame with an HMAC over the exporter; after that the plain `ide-wire` frames run inside TLS. The crate does not depend on `ide-core`, so the iPhone app builds it.

```mermaid
flowchart LR
    device["device: Mac or iPhone"] -->|"TCP to a loopback or tailnet address"| tls["TLS 1.3, pinned fingerprint"]
    tls -->|"Opening::Pair: name, SPAKE2 message from the code"| pairing["server: a code is open, at most 5 tries"]
    pairing -->|"Answer::Challenge"| confirm["Opening::Confirm"]
    confirm -->|"Answer::Paired: device id, key, fingerprint"| device
    tls -->|"Opening::Prove: device, HMAC(key, exporter)"| admit["admit: known device, proof holds"]
    admit -->|"Answer::Refused"| closed["connection closed before the hub"]
    admit -->|"Answer::Admitted"| pump["pump: ide-wire frames inside TLS"]
```

The client's side is in [`src/dial.rs`](src/dial.rs), the server's in [`src/admit.rs`](src/admit.rs).
