# term-base

Only `ide-core` under the paths Tapa's terminal crates knew (`term_base::lane`, `term_base::home`, `term_base::Spawner` and the rest), so the crates Tapa still keeps a copy of build unchanged while they move to Dango one by one. Everything that was here merged into `ide-core` in phase 15 stage 2b (E204): the doubled modules became one each, the rest moved over, its texts are in `ide-core/strings`. Dango's own crates use `ide-core` directly; this crate goes in stage 7.

```mermaid
flowchart LR
    copies["Tapa's remaining copied crates and its app"] -->|"term_base::…"| thin["term-base: pub use ide_core::…"]
    thin --> core["ide-core"]
    dango["Dango's crates, the term-* crates here"] -->|"ide_core::…"| core
```
