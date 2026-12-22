# pake-cpace

A copy of https://github.com/1Password/cpace at commit 7e2e42c7d359969f4356292c2bd2cf3ff6eeeecc, which is not on crates.io: the crate called `pake-cpace` there is another implementation. The source is unchanged; `Cargo.toml` asks for `curve25519-dalek` 5.1.0 instead of 4, which has the fix for RUSTSEC-2026-0620. `rustfmt.toml` is added, so that `cargo fmt` here keeps the original line width. The crate's own tests, with the values of the specification, pass with it (`cargo test` in a copy outside this workspace).

Cure53 audited the implementation in December 2022 without a security finding; the report is `assets/2022-Cure53-Audit.pdf` of that repository. 1Password published the source later, in June 2026, as a single commit, so the report names no commit to compare with. The curve arithmetic of `curve25519-dalek` was not part of the audit.
