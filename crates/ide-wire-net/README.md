# ide-wire-net

The network leg of the server protocol (docs/phase-22.md, E292, E293), for clients reaching a server over Tailscale or an ssh tunnel instead of the local socket. TLS 1.3 through rustls with ring, so it builds for Linux and the iPhone; the server's self-signed certificate is pinned by its SHA-256 fingerprint. A device pairs once with the six-digit code the server shows: both sides run CPace with it, bound to the TLS session's exporter, so the code never crosses the wire, and each confirms to the other that it knows it. The device makes its own Ed25519 key pair and shows it as a self-signed client certificate of TLS; the server keeps the public half alone (docs/phase-32.md, E466). Every later connection shows that certificate and may name the pair that replaces it once it is old; after that the plain `ide-wire` frames run inside TLS. A device paired before protocol 6 still shares a 256-bit key with the server, proves it once more with an HMAC over the exporter, and its own key pair takes over in that connection. The crate does not depend on `ide-core`, so the iPhone app builds it.

```mermaid
flowchart LR
    device["device: Mac or iPhone"] -->|"TCP to a loopback or tailnet address"| tls["TLS 1.3, pinned fingerprint, the device's certificate"]
    tls -->|"Opening::Pair: name, CPace message from the code"| pairing["server: a code is open, at most 5 tries"]
    pairing -->|"Answer::Challenge"| confirm["Opening::Confirm"]
    confirm -->|"Answer::Registered: device id, fingerprint"| device
    tls -->|"Opening::Connect: the next key, if one is due"| admit["admit: the certificate's key is a paired device's"]
    tls -->|"Opening::Prove: device, HMAC(shared key, exporter)"| admit
    admit -->|"Answer::Refused"| closed["connection closed before the hub"]
    admit -->|"Answer::Admitted, Answer::Enrolled"| pump["pump: ide-wire frames inside TLS"]
```

For another implementation: the pairing is CPace as of [draft-irtf-cfrg-cpace-06](https://datatracker.ietf.org/doc/draft-irtf-cfrg-cpace/06/) over Ristretto255 with SHA-512, the device as the initiator. The password is the code's digits in ASCII; `exporter` is the 32 bytes of the TLS exporter `EXPORTER-dango-pairing` without a context; the session id is its first 16 bytes; the channel identifier is the SHA-512 of `lv_cat("dango-device", "dango-server", exporter)`. The messages carry the point alone, and the confirmations are the draft's, the server's first; all of them go in hexadecimal. The library is [`vendor/pake-cpace`](../../vendor/pake-cpace/PATCHES.md), which Cure53 audited.

The client's side is in [`src/dial.rs`](src/dial.rs), the server's in [`src/admit.rs`](src/admit.rs).
