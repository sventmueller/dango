//! How fast the core alone parses each kind of output of `perf suite` (E26), without PTY, session or drawing, so a
//! profile shows the core's own share: `cargo test --release -p term-vt --test throughput -- --ignored --nocapture`,
//! after `make perf-suite` made the files in `target/perf/suite`. `TERM_VT_KINDS` picks kinds, comma-separated.

#![allow(clippy::unwrap_used, reason = "a measurement, which fails loudly")]

use std::time::Instant;

use term_vt::{Size, Terminal};

const RUNS: usize = 5;

#[test]
#[ignore = "a measurement, which needs the files of `perf suite`"]
fn the_core_parses_each_kind_of_output_at() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/perf/suite");
    let kinds = std::env::var("TERM_VT_KINDS").unwrap_or_else(|_| "ascii,sgr,sgr256,cjk,cursor".into());
    for kind in kinds.split(',') {
        let Ok(data) = std::fs::read(dir.join(format!("{kind}.txt"))) else {
            println!("{kind}: no file in {}", dir.display());
            continue;
        };
        let mut rates = Vec::new();
        for _ in 0..RUNS {
            let mut terminal = Terminal::new(
                Size {
                    columns: 200,
                    lines: 60,
                },
                10_000,
            );
            let started = Instant::now();
            for chunk in data.chunks(64 * 1024) {
                terminal.advance(chunk);
                drop(terminal.take_events());
            }
            if std::env::var_os("TERM_VT_BYTES").is_some() {
                println!("{kind}: history {} MB", terminal.grid().history.bytes() / 1_000_000);
            }
            #[expect(clippy::cast_precision_loss, reason = "a size in bytes as megabytes")]
            rates.push(data.len() as f64 / 1e6 / started.elapsed().as_secs_f64());
        }
        rates.sort_by(f64::total_cmp);
        println!("{kind}: median {:.0} MB/s over {RUNS} runs", rates[RUNS / 2]);
    }
}
