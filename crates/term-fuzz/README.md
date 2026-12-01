# term-fuzz

Tapa's own, test-only. The output generator of the differential fuzzing (E11.3) and libghostty-vt as the core to compare `term-vt` with: `make ghostty-vt` builds it, and without it `tests/ghostty.rs` skips the comparison. `TERM_FUZZ_CASES` and `TERM_FUZZ_SEED` choose how many cases run and from which seed.
