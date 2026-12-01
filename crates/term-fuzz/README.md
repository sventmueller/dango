# term-fuzz

Tapa's own, test-only. The output generator of the differential fuzzing (E11.3) and libghostty-vt as the core to compare `term-vt` with: `make ghostty-vt` builds it, and without it `tests/ghostty.rs` skips the comparison. `TERM_FUZZ_CASES` and `TERM_FUZZ_SEED` choose how many cases run and from which seed.

```mermaid
flowchart TB
    make["make ghostty-vt"] -->|"builds the archive in the tools folder"| lib[("libghostty-vt.a")]
    build["build.rs"] -->|"GHOSTTY_VT_DIR or the tools folder: link statically, cfg(ghostty)"| lib
    test["tests/ghostty.rs, proptest"] -->|"config(): TERM_FUZZ_CASES, TERM_FUZZ_SEED"| output["ghostty_output(): up to 60 pieces"]
    output -->|"known_difference: case not compared"| skip["prop_assume drops it"]
    output -->|"ghostty::screen: C API, cell by cell"| ghostty["Ghostty's Screen"]
    lib -->|"not built: AVAILABLE false, comparison skipped"| ghostty
    output -->|"term-vt Terminal::advance"| own["own core's Screen"]
    ghostty -->|"render, compare"| verdict["the same screen, or a shrunk failing case"]
    own -->|"render, compare"| verdict
```
