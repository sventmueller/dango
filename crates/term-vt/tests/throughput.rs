//! How fast the core alone parses each kind of output of `perf suite` (E26), without PTY, session or drawing, so a
//! profile shows the core's own share: `cargo test --release -p term-vt --test throughput -- --ignored --nocapture`,
//! after `make perf-suite` made the files in `target/perf/suite`. `TERM_VT_KINDS` picks kinds, comma-separated.
//!
//! Besides the kinds of the suite, three measure plain ASCII after a protocol left state behind: a kitty image in the
//! history (`ascii_image`), one on the alternate screen (`ascii_alt_image`) and a registered glyph (`ascii_glyph`).
//!
//! `TERM_VT_BASELINE=1` keeps each kind's median in `target/perf/suite/core-baseline.json`; `TERM_VT_GATE=1` fails when
//! a kind is more than 5 % slower than there (E6), or has no file or no baseline.

#![allow(clippy::unwrap_used, reason = "a measurement, which fails loudly")]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Instant;

use term_vt::{Size, Terminal};

const RUNS: usize = 5;

/// How much slower than its baseline a kind may become before the gate fails.
const TOLERANCE: f64 = 0.05;

const KINDS: &str = "ascii,sgr,sgr256,cjk,cursor,ascii_image,ascii_alt_image,ascii_glyph";

/// The medians the gate compares with, in MB/s by kind.
type Baseline = BTreeMap<String, f64>;

/// A 2 × 2 RGBA image sent directly and placed at the cursor.
const IMAGE: &[u8] = b"\x1b_Ga=T,f=32,s=2,v=2,q=2;/wAA/wD/AP8AAP///////w==\x1b\\";

/// A square registered for U+100000 in the Glyph Protocol.
const GLYPH: &[u8] = b"\x1b_25a1;r;cp=100000;fmt=vg;vb=0,0,24,24;fill=nonzero,fg:M2 2h20v20H2z\x1b\\";

/// The file a kind feeds and what is shown to the terminal before it, through `Terminal::advance` alone.
fn kind(name: &str) -> (&str, fn(&mut Terminal)) {
    match name {
        "ascii_image" => ("ascii", image_in_history),
        "ascii_alt_image" => ("ascii", image_on_alternate_screen),
        "ascii_glyph" => ("ascii", glyph_registered),
        other => (other, |_| {}),
    }
}

fn image_in_history(terminal: &mut Terminal) {
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[H");
    terminal.advance(IMAGE);
    terminal.advance(&b"\r\n".repeat(terminal.size().lines));
}

fn image_on_alternate_screen(terminal: &mut Terminal) {
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[?1049h\x1b[H");
    terminal.advance(IMAGE);
    terminal.advance(b"\x1b[?1049l");
}

fn glyph_registered(terminal: &mut Terminal) {
    terminal.advance(GLYPH);
}

fn new_terminal() -> Terminal {
    Terminal::new(
        Size {
            columns: 200,
            lines: 60,
        },
        10_000,
    )
}

fn suite() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/perf/suite")
}

fn baseline_file() -> PathBuf {
    suite().join("core-baseline.json")
}

fn switched_on(variable: &str) -> bool {
    std::env::var(variable).is_ok_and(|value| value == "1")
}

#[test]
#[ignore = "a measurement, which needs the files of `perf suite`"]
fn the_core_parses_each_kind_of_output_at() {
    let (renew, gate) = (switched_on("TERM_VT_BASELINE"), switched_on("TERM_VT_GATE"));
    assert!(!(renew && gate), "TERM_VT_BASELINE and TERM_VT_GATE exclude each other");
    let kinds = std::env::var("TERM_VT_KINDS").unwrap_or_else(|_| KINDS.into());
    let mut medians = Vec::new();
    for name in kinds.split(',') {
        let (file, prepare) = kind(name);
        let Ok(data) = std::fs::read(suite().join(format!("{file}.txt"))) else {
            println!("{name}: no file in {}", suite().display());
            medians.push((name.to_string(), f64::NAN));
            continue;
        };
        let median = median_rate(name, &data, prepare);
        println!("{name}: median {median:.0} MB/s over {RUNS} runs");
        medians.push((name.to_string(), median));
    }
    if renew {
        let mut kept: Baseline = std::fs::read_to_string(baseline_file())
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        kept.extend(medians.iter().filter(|(_, median)| median.is_finite()).cloned());
        std::fs::write(baseline_file(), serde_json::to_string_pretty(&kept).unwrap()).unwrap();
        println!("baseline in {}", baseline_file().display());
    }
    if gate {
        let text = std::fs::read_to_string(baseline_file())
            .unwrap_or_else(|_| panic!("no {}; write it with TERM_VT_BASELINE=1", baseline_file().display()));
        let failures = slower(&serde_json::from_str(&text).unwrap(), &medians);
        assert!(failures.is_empty(), "slower than the baseline: {}", failures.join("; "));
    }
}

/// The median of `RUNS` runs of feeding `data` in 64 KiB chunks into a new terminal that `prepare` set up, in MB/s.
fn median_rate(name: &str, data: &[u8], prepare: fn(&mut Terminal)) -> f64 {
    let mut rates = Vec::new();
    for _ in 0..RUNS {
        let mut terminal = new_terminal();
        prepare(&mut terminal);
        drop(terminal.take_events());
        let started = Instant::now();
        for chunk in data.chunks(64 * 1024) {
            terminal.advance(chunk);
            drop(terminal.take_events());
        }
        if std::env::var_os("TERM_VT_BYTES").is_some() {
            println!("{name}: history {} MB", terminal.grid().history().bytes() / 1_000_000);
        }
        #[expect(clippy::cast_precision_loss, reason = "a size in bytes as megabytes")]
        rates.push(data.len() as f64 / 1e6 / started.elapsed().as_secs_f64());
    }
    rates.sort_by(f64::total_cmp);
    rates[RUNS / 2]
}

/// The kinds of `medians` more than `TOLERANCE` slower than in `baseline`, or without a measurement or a baseline.
fn slower(baseline: &Baseline, medians: &[(String, f64)]) -> Vec<String> {
    medians
        .iter()
        .filter_map(|(name, median)| match baseline.get(name) {
            _ if !median.is_finite() => Some(format!("{name}: not measured")),
            None => Some(format!("{name}: no baseline")),
            Some(kept) if *median < kept * (1.0 - TOLERANCE) => Some(format!(
                "{name}: {median:.0} MB/s, {:.1} % below {kept:.0}",
                (1.0 - median / kept) * 100.0
            )),
            Some(_) => None,
        })
        .collect()
}

#[test]
fn the_gate_fails_only_on_a_kind_more_than_five_percent_slower() {
    let baseline = Baseline::from([("ascii".into(), 400.0), ("cjk".into(), 200.0)]);
    let within = [("ascii".to_string(), 381.0), ("cjk".to_string(), 230.0)];
    assert!(slower(&baseline, &within).is_empty());
    let failures = slower(&baseline, &[("ascii".to_string(), 378.0), ("cjk".to_string(), 200.0)]);
    assert_eq!(failures, ["ascii: 378 MB/s, 5.5 % below 400"]);
    let unknown = slower(&baseline, &[("sgr".to_string(), 100.0), ("cjk".to_string(), f64::NAN)]);
    assert_eq!(unknown, ["sgr: no baseline", "cjk: not measured"]);
}

#[test]
fn each_sticky_kind_leaves_its_state_before_plain_ascii() {
    for name in ["ascii_image", "ascii_alt_image", "ascii_glyph"] {
        assert_eq!(kind(name).0, "ascii", "{name} feeds the plain ASCII file");
    }

    let mut terminal = new_terminal();
    kind("ascii_image").1(&mut terminal);
    assert!(terminal.visible_images().is_empty(), "the image's row left the screen");
    terminal.grid_mut().scroll_view(1000);
    assert_eq!(terminal.visible_images().len(), 1, "it is in the history");

    let mut terminal = new_terminal();
    terminal.set_cell_pixels(10, 20);
    terminal.advance(b"\x1b[?1049h\x1b[H");
    terminal.advance(IMAGE);
    assert_eq!(
        terminal.visible_images().len(),
        1,
        "the image shows on the alternate screen"
    );
    let mut terminal = new_terminal();
    kind("ascii_alt_image").1(&mut terminal);
    assert!(
        !terminal.modes().contains(term_vt::term::Modes::ALT_SCREEN),
        "the ASCII goes to the main screen"
    );
    assert!(terminal.visible_images().is_empty());

    let mut terminal = new_terminal();
    kind("ascii_glyph").1(&mut terminal);
    assert_eq!(terminal.glossary().len(), 1);
    assert!(kind("ascii").0 == "ascii" && kind("cursor").0 == "cursor");
}
