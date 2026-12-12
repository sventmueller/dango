# ide-cloud-web

The private CloudKit database of `iCloud.app.dango` through CloudKit Web Services (docs/phase-22.md, E298), for the Linux server, which has no Apple frameworks. It speaks REST over `ide-net` with the container's API token, compiled in from `assets/cloudkit/web-tokens.json`, and the user's web token, which a Mac fetches with `CKFetchWebAuthTokenOperation` and hands over through `ide-server cloud-token`. The web token lives in a 0600 file and is replaced by the one each response returns; a refused one marks the file stale, and nothing is sent until a Mac pairs again. Requests keep to the pacing and the lanes of phase 21 (`ide-cloud`'s neutral parts), encrypted twin fields go out with `isEncrypted` (E272), and the polling waits 2 s while the iPhone's presence record is fresh, else 60 s.

```mermaid
flowchart LR
    mac["the Mac: CKFetchWebAuthTokenOperation"] -->|"ssh: ide-server cloud-token (stdin)"| token["token: 0600 file, stale flag"]
    bridge["ide-server's iPhone bridge"] -->|"query, lookup, modify"| client["WebCloud"]
    client --> pace["pace: phase-21 lanes and quota"]
    pace --> transport["transport: HTTPS over ide-net"]
    token -->|"ckWebAuthToken"| transport
    transport -->|"response with the next web token"| token
    transport -->|"421, 401"| stale["token marked stale: Kopplung erneuern"]
    transport -->|"records, asset downloadURL"| client
    cadence["cadence: 2 s while the iPhone is here, else 60 s"] --> bridge
```

The API is documented in [`src/lib.rs`](src/lib.rs).
