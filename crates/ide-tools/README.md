# ide-tools

The language servers, checkers and formatters the app installs into its tools folder, each pinned to one version with its origin, its checksums and its dependencies (E555 in docs/phase-37.md). `ide-lsp` installs them, `cargo xtask tools` reports which have newer releases (R201). Nothing here runs or loads anything.

```mermaid
flowchart LR
    pins["pins: version, checksums, licence, what it needs"] --> pin["Tool::pin"]
    locks[("locks/: npm lock files")] --> pins
    pin --> lsp["ide-lsp: installs into the tools folder"]
    pin --> report["cargo xtask tools: which pins have newer releases"]
    pin --> settings["the settings' page of the languages"]
```

## Moving a pin

- **Archives:** download the file of both processors from the project's official release, take `shasum -a 256` of what arrived, compare it with the digest the release publishes, and change version, address and digest in `src/pins.rs` together.
- **npm:** change the version in `locks/<id>/package.json`, run `npm install --package-lock-only --ignore-scripts` in that folder and copy the version into `src/pins.rs`. No package may need its install script; the tests refuse one that is not named there with its reason.
- **Go:** `go install <module>@<version>` and copy the `mod` and `dep` lines of `go version -m` into the pin.
- **gem:** pin the gem and everything it depends on, dependencies first.

The API is documented in [`src/lib.rs`](src/lib.rs).
