use super::*;

fn rust_lines(count: usize) -> String {
    let shapes = [
        "    let value_{n} = compute(\"label {n}\", {n}) + 0x{n:x}; // note {n}",
        "    if value_{n} > {n} {{ return Err(Error::new(\"too big\")); }}",
        "    /* block comment {n} */ items.push(Item {{ id: {n}, name: String::from(\"x\") }});",
        "fn helper_{n}(input: &str) -> Result<usize, Error> {{",
        "}}",
    ];
    (0..count)
        .map(|n| {
            let shape = shapes[n % shapes.len()];
            shape
                .replace("{n:x}", &format!("{n:x}"))
                .replace("{n}", &n.to_string())
                .replace("{{", "{")
                .replace("}}", "}")
                + "\n"
        })
        .collect()
}

/// `count` lines of Markdown with every kind of block splat colours, a section of 18 lines over and over.
fn markdown_lines(count: usize) -> String {
    let section = [
        "## Section {n}",
        "",
        "Text with **bold**, *emphasis*, `code {n}` and a [link {n}](https://example.org/{n}), long enough to wrap.",
        "More of the same paragraph with _more_ words and ~~struck~~ ones, and a formula $x_{n}^2$ in it.",
        "",
        "- item {n} with `code`",
        "- [ ] task {n}",
        "",
        "> A quote {n} with a <b>tag</b>",
        "",
        "| col | value |",
        "|-----|-------|",
        "| a{n} | {n} |",
        "",
        "```rust",
        "fn f_{n}() -> u32 { let s = \"{n}\"; {n} }",
        "```",
        "",
    ];
    (0..count)
        .map(|n| section[n % section.len()].replace("{n}", &(n / section.len()).to_string()) + "\n")
        .collect()
}

/// Per keystroke, in CPU time: the edit, then lexing the visible lines.
fn type_in(document: &mut Document, keystrokes: usize) -> (Duration, Duration) {
    let mut times = Vec::with_capacity(keystrokes);
    for k in 0..keystrokes {
        let line = 5000 + (k % 40);
        let byte = document.text().line_content(line).unwrap().end;
        let at = document.text().byte_to_utf16(byte).unwrap();
        let typed = if k % 7 == 6 { "\n" } else { "x" };
        let start = thread_time();
        document
            .apply(Edit {
                range_utf16: at..at,
                text: typed.into(),
            })
            .unwrap();
        document.highlight(line.saturating_sub(30)..line + 30);
        times.push(thread_time().saturating_sub(start));
    }
    times.sort();
    (times[times.len() / 2], times[times.len() - 1])
}

#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn budget_typing_in_ten_thousand_lines_of_rust_stays_far_below_a_frame() {
    let mut document = Document::untitled(&rust_lines(10_000));
    document.set_language(Language::named("rust"));
    document.highlight(4970..5040);
    let (median, slowest) = type_in(&mut document, 200);
    ide_core::perf::durations("ide-document: a keystroke in 10 000 lines of Rust, median", &[median]);
    ide_core::perf::durations("ide-document: a keystroke in 10 000 lines of Rust, slowest", &[slowest]);
    assert!(
        slowest < Duration::from_millis(8),
        "median {median:?}, slowest {slowest:?}"
    );
}

#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn budget_typing_in_ten_thousand_lines_of_markdown_stays_below_a_frame() {
    let mut document = Document::untitled(&markdown_lines(10_000));
    document.set_language(Some(Language::MARKDOWN));
    let start = Instant::now();
    document.highlight(4970..5040);
    let opened = start.elapsed();
    ide_core::testing::eventually(Duration::from_secs(20), "the whole highlighting", || {
        document.highlight_more(Duration::from_millis(4));
        document.is_highlighted()
    });
    let (median, slowest) = type_in(&mut document, 200);
    ide_core::perf::durations("ide-document: the first screen of 10 000 lines of Markdown", &[opened]);
    ide_core::perf::durations(
        "ide-document: a keystroke in 10 000 lines of Markdown, median",
        &[median],
    );
    ide_core::perf::durations(
        "ide-document: a keystroke in 10 000 lines of Markdown, slowest",
        &[slowest],
    );
    println!(
        "Markdown, 10 000 lines: parsed for the first screen in {opened:?}; keystroke median {median:?}, slowest {slowest:?}"
    );
    assert!(
        slowest < Duration::from_millis(8),
        "median {median:?}, slowest {slowest:?}"
    );
}

#[test]
fn opening_a_large_file_lexes_only_what_is_shown() {
    let text = rust_lines(40_000);
    let mut document = Document::untitled(&text);
    document.set_language(Language::named("rust"));
    assert_eq!(document.highlight(0..60), Some(0..60));
    assert!(!document.is_highlighted());
    assert!(document.spans(60).is_empty() && document.spans(39_000).is_empty());
}

#[test]
#[ignore = "a timing budget (E25), run by make perf on an idle Mac"]
fn budget_the_first_screen_of_a_large_file_is_lexed_at_once() {
    let text = rust_lines(40_000);
    let mut times: Vec<_> = (0..5)
        .map(|_| {
            let mut document = Document::untitled(&text);
            document.set_language(Language::named("rust"));
            let start = Instant::now();
            document.highlight(0..60);
            start.elapsed()
        })
        .collect();
    ide_core::perf::durations("ide-document: lexing the first screen of 40 000 lines", &times);
    times.sort();
    let first_screen = times[times.len() / 2];
    assert!(first_screen < Duration::from_millis(100), "{first_screen:?}");
}

/// The Markdown part of `budgets`: the first screen of 10 000 lines, typing, and a keystroke that opens a code block
/// and so restyles everything below it.
fn markdown_budgets() {
    let mut document = Document::untitled(&markdown_lines(10_000));
    document.set_language(Some(Language::MARKDOWN));
    while !document.is_highlighted() {
        document.highlight_more(Duration::from_millis(4));
    }
    let (median, slowest) = type_in(&mut document, 2000);
    ide_core::perf::durations(
        "ide-document: 2000 keystrokes in 10 000 lines of Markdown, median",
        &[median],
    );
    println!("keystroke in 10 000 lines of Markdown: median {median:?}, slowest {slowest:?}");
    let at = document
        .text()
        .byte_to_utf16(document.text().line_bytes(5000).unwrap().start)
        .unwrap();
    let start = thread_time();
    document
        .apply(Edit {
            range_utf16: at..at,
            text: "```\n".into(),
        })
        .unwrap();
    document.highlight(4970..5040);
    println!(
        "opening a code block at line 5000: {:?} for the screen",
        thread_time().saturating_sub(start)
    );
    let start = Instant::now();
    while !document.is_highlighted() {
        document.highlight_more(Duration::from_millis(4));
    }
    println!("and {:?} in slices of 4 ms for the rest", start.elapsed());
    for lines in [10_000, 100_000, 400_000] {
        let text = markdown_lines(lines);
        let start = Instant::now();
        let mut document = Document::untitled(&text);
        document.set_language(Some(Language::MARKDOWN));
        document.highlight(0..60);
        let first = start.elapsed();
        while !document.is_highlighted() {
            document.highlight_more(Duration::from_millis(4));
        }
        println!(
            "Markdown, {lines} lines ({} KB): first screen {first:?}, all styled after {:?}",
            text.len() / 1024,
            start.elapsed()
        );
        if lines == 100_000 {
            let (median, slowest) = type_in(&mut document, 500);
            println!("keystroke in {lines} lines of Markdown: median {median:?}, slowest {slowest:?}");
        }
    }
}

/// Release timings of the performance budgets (E25): `cargo test --release -p ide-document -- --ignored --nocapture budget`.
#[test]
#[ignore = "a measurement, meaningful only in a release build"]
fn budgets() {
    let ten_k = rust_lines(10_000);
    let start = Instant::now();
    let mut document = Document::untitled(&ten_k);
    document.set_language(Language::named("rust"));
    document.highlight(0..usize::MAX);
    println!(
        "10 000 lines ({} KB): open and lex all {:?}",
        ten_k.len() / 1024,
        start.elapsed()
    );
    let (median, slowest) = type_in(&mut document, 2000);
    ide_core::perf::durations(
        "ide-document: 2000 keystrokes in 10 000 lines of Rust, median",
        &[median],
    );
    println!("keystroke in 10 000 lines: median {median:?}, slowest {slowest:?}");
    markdown_budgets();

    let dir = scratch("budgets");
    let path = dir.join("big.rs");
    let mut big = String::new();
    while big.len() < 10 << 20 {
        big.push_str(&ten_k);
    }
    fs::write(&path, &big).unwrap();
    let start = Instant::now();
    let mut document = Document::open(&path).unwrap();
    let opened = start.elapsed();
    ide_core::perf::durations("ide-document: reading and building 10 MB", &[opened]);
    document.highlight(0..60);
    println!(
        "10 MB ({} lines): read and build {opened:?}, first screen lexed {:?} in all",
        document.text().line_count(),
        start.elapsed()
    );
    let start = Instant::now();
    while !document.is_highlighted() {
        document.highlight_more(Duration::from_millis(4));
    }
    println!("10 MB: lexing the rest in slices of 4 ms took {:?}", start.elapsed());
    let (median, slowest) = type_in(&mut document, 500);
    ide_core::perf::durations("ide-document: a keystroke in 10 MB, median", &[median]);
    println!("keystroke in 10 MB: median {median:?}, slowest {slowest:?}");
    let start = Instant::now();
    let folds = document.folds(4).len();
    println!("10 MB: {folds} folds in {:?}", start.elapsed());
    let edited = document.text().to_string().replacen("value_15 ", "value_fifteen ", 1);
    let start = Instant::now();
    let changes = document.replace_all(&edited).unwrap();
    println!(
        "10 MB: replace_all with one change: {} edit(s) in {:?}",
        changes.len(),
        start.elapsed()
    );
    document
        .apply(Edit {
            range_utf16: 0..0,
            text: "{".into(),
        })
        .unwrap();
    document.highlight(0..1);
    let start = Instant::now();
    let pair = document.matching_bracket(0);
    println!(
        "10 MB: a bracket without partner searched through {} lines in {:?} ({pair:?})",
        crate::syntax::BRACKET_LINES,
        start.elapsed()
    );
}
