//! Streaming into long timelines, native text reuse and catching up background tabs, without a live agent.

use objc2::rc::Retained;
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use objc2::MainThreadOnly;
use objc2_app_kit::{NSAttributedStringAttributeFixing, NSTextView};
use objc2_foundation::{NSAttributedString, NSRange, NSURL};
use serde_json::{Value, json};

use super::{check, finish, give_up, helpers, snapshot};
use ide_ui_agent::AgentTab;

const NAME: &str = "agent-perf";

pub(crate) fn run() {
    helpers::open_project(NAME, "stream-project", &[], |controller| {
        let mut tabs = Vec::new();
        for entries in [1000, 10_000, 1000, 1000] {
            let tab = ide_ui_agent::probe::open_replay(&controller).expect("replay tab");
            ide_ui_agent::probe::tab(&tab).feed(&history(entries));
            if entries == 10_000 {
                append_tools(&tab);
            }
            begin(&tab);
            tabs.push(tab);
        }
        let background = &tabs[..3];
        let built: Vec<_> = background
            .iter()
            .map(|tab| ide_ui_agent::probe::timeline(tab).built())
            .collect();
        for _ in 0..50 {
            for tab in background {
                append(tab, "background **text**\n\n");
            }
        }
        check(
            "background streaming builds no cards",
            background
                .iter()
                .zip(built)
                .all(|(tab, before)| ide_ui_agent::probe::timeline(tab).built() == before),
            "three hidden tabs, 150 updates",
        );
        let bench = Rc::new(RefCell::new(Benchmark {
            tabs,
            case: 0,
            view: None,
            times: Vec::new(),
            before: 0,
            slowest: (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0),
        }));
        helpers::next_turn(move || prepare_case(bench));
    });
}

fn append_tools(tab: &AgentTab) {
    let old = ide_ui_agent::probe::timeline(tab).count();
    let started = Instant::now();
    for n in 0..50 {
        ide_ui_agent::probe::tab(tab).feed(
            &json!({
                "type":"assistant", "parent_tool_use_id":null, "uuid":format!("tool-message-{n}"),
                "message":{"id":format!("tool-message-{n}"),"role":"assistant","content":[
                    {"type":"tool_use","id":format!("tool-{n}"),"name":"Read","input":{"file_path":"example.txt"}}
                ]}
            })
            .to_string(),
        );
    }
    check(
        "new tool entries append to a 10000-card timeline",
        ide_ui_agent::probe::timeline(tab).count() == old + 50,
        format!("50 appends in {} ms", started.elapsed().as_millis()),
    );
}

pub(super) fn history(entries: usize) -> String {
    let mut lines = Vec::new();
    for n in 0..entries / 2 {
        lines.push(format!(">> {}", json!({"type":"user", "uuid":format!("u{n}"), "message":{"role":"user","content":[{"type":"text","text":format!("Question {n}")}]}})));
        lines.push(json!({"type":"assistant", "message":{"id":format!("m{n}"),"role":"assistant","content":[{"type":"text","text":"A completed **answer**."}]}, "uuid":format!("a{n}")}).to_string());
    }
    lines.join("\n")
}

fn frame(event: Value) -> String {
    json!({"type":"stream_event", "event":event, "parent_tool_use_id":null}).to_string()
}

pub(super) fn begin(tab: &AgentTab) {
    ide_ui_agent::probe::tab(tab).feed(&frame(
        json!({"type":"message_start", "message":{"id":"live", "role":"assistant", "usage":{}}}),
    ));
    ide_ui_agent::probe::tab(tab).feed(&frame(
        json!({"type":"content_block_start", "index":0, "content_block":{"type":"text", "text":"Start\n\n"}}),
    ));
    ide_ui_agent::probe::timeline(tab).scroll_to_end();
}

pub(super) fn append(tab: &AgentTab, text: &str) {
    ide_ui_agent::probe::tab(tab).feed(&frame(
        json!({"type":"content_block_delta", "index":0, "delta":{"type":"text_delta", "text":text}}),
    ));
}

fn comparison(tab: &AgentTab, view: &NSTextView) -> Result<(), String> {
    let thread = tab.view_snapshot();
    let Some(entry) = thread.entries(&ide_thread::Lane::Main).last() else {
        return Err("no entry".into());
    };
    let ide_thread::EntryKind::AgentMessage(message) = &entry.kind else {
        return Err("no answer".into());
    };
    let full = ide_ui_agent::probe::answer_text(view.mtm(), &message.markdown);
    let expected = objc2_app_kit::NSTextStorage::new();
    expected.setAttributedString(&full);
    // The live storage substitutes fonts for emoji and other missing glyphs as it fixes attributes.
    expected.fixAttributesInRange(NSRange::new(0, expected.length()));
    // SAFETY: CardText owns its storage; this only retains it for reading attributes.
    let Some(storage) = (unsafe { view.textStorage() }) else {
        return Err("no storage".into());
    };
    if full.string().to_string() != view.string().to_string() {
        return Err("text differs".into());
    }
    if let Some(i) = (0..full.length()).find(|i| attributes(&expected, *i) != attributes(&storage, *i)) {
        return Err(format!(
            "UTF-16 {i}: expected {:?}, got {:?}",
            attributes(&expected, i),
            attributes(&storage, i)
        ));
    }
    Ok(())
}

fn attributes(text: &NSAttributedString, index: usize) -> (Option<String>, Option<String>) {
    use crate::util::constant;
    use objc2_app_kit::{NSFont, NSFontAttributeName, NSLinkAttributeName};
    let font_key = constant!(NSFontAttributeName);
    let link_key = constant!(NSLinkAttributeName);
    // SAFETY: The caller only visits valid UTF-16 positions; a null range pointer asks for no range.
    let font = unsafe { text.attribute_atIndex_effectiveRange(font_key, index, std::ptr::null_mut()) };
    // SAFETY: The caller only visits valid UTF-16 positions; a null range pointer asks for no range.
    let link = unsafe { text.attribute_atIndex_effectiveRange(link_key, index, std::ptr::null_mut()) };
    (
        font.and_then(|font| font.downcast::<NSFont>().ok())
            .map(|font| format!("{}:{}", font.fontName(), font.pointSize())),
        link.and_then(|link| link.downcast::<NSURL>().ok())
            .and_then(|url| url.absoluteString())
            .map(|url| url.to_string()),
    )
}

fn markdown(tab: &AgentTab) {
    let chunks = [
        "## A heading\n\n",
        "An **open",
        " emphasis** and [reference][target].\n\n",
        "```rust\nfn main() {",
        " println!(\"😀\"); }\n```\n\n",
        "| a | b |\n|---|---|\n",
        "| x | y |\n\n",
        "A note[^a].\n\n",
        "[target]: https://example.com\n\n",
        "[^a]: Defined later.\n\n",
        "العربية und Deutsch.\n\n",
    ];
    let mut errors = Vec::new();
    for (n, chunk) in chunks.into_iter().enumerate() {
        append(tab, chunk);
        match ide_ui_agent::probe::timeline(tab).streaming_text() {
            Some(view) => {
                if let Err(why) = comparison(tab, &view) {
                    errors.push(format!("chunk {n}: {why}"));
                }
            }
            None => errors.push(format!("chunk {n}: no view")),
        }
    }
    check(
        "incremental Markdown matches a full render",
        errors.is_empty(),
        if errors.is_empty() {
            "open emphasis, code, tables, late references, footnotes, Unicode and RTL".to_string()
        } else {
            errors.join("; ")
        },
    );
}

struct Benchmark {
    tabs: Vec<Rc<AgentTab>>,
    case: usize,
    view: Option<Retained<NSTextView>>,
    times: Vec<Duration>,
    before: usize,
    slowest: (Duration, Duration, Duration, usize),
}

/// The running benchmark, carried from step to step.
type Bench = Rc<RefCell<Benchmark>>;

/// The pause between two timed updates, about two frames, as a stream delivers them.
const SAMPLE_GAP: Duration = Duration::from_millis(30);

const CHUNK: &str = "A completed paragraph with **bold** text and `code`.\n\n";

fn current(bench: &Bench) -> (Rc<AgentTab>, usize, bool) {
    let bench = bench.borrow();
    (
        bench.tabs[bench.case / 2].clone(),
        if bench.case.is_multiple_of(2) { 10_000 } else { 100_000 },
        bench.case.is_multiple_of(2),
    )
}

fn prepare_case(bench: Bench) {
    let (tab, bytes, first) = current(&bench);
    tab.select();
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    if first {
        markdown(&tab);
    }
    let current = tab
        .view_snapshot()
        .entries(&ide_thread::Lane::Main)
        .last()
        .and_then(|entry| {
            if let ide_thread::EntryKind::AgentMessage(message) = &entry.kind {
                Some(message.markdown.len())
            } else {
                None
            }
        })
        .unwrap_or(0);
    append(&tab, &CHUNK.repeat(bytes.saturating_sub(current) / CHUNK.len()));
    ide_ui_agent::probe::timeline(&tab).settle();
    helpers::next_turn(move || begin_samples(bench));
}

fn begin_samples(bench: Bench) {
    let (tab, _, _) = current(&bench);
    ide_ui_agent::probe::timeline(&tab).settle();
    let Some(view) = ide_ui_agent::probe::timeline(&tab).streaming_text() else {
        return give_up(NAME, "streaming answer has a text view");
    };
    view.setSelectedRange(NSRange::new(0, 3));
    {
        let mut bench = bench.borrow_mut();
        bench.view = Some(view);
        bench.before = ide_ui_agent::probe::timeline(&tab).built();
    }
    // The gap is a stream's pace between updates, part of what is measured, so no state ends it.
    helpers::after(SAMPLE_GAP, move || sample(bench));
}

fn sample(bench: Bench) {
    let (tab, _, _) = current(&bench);
    let began = Instant::now();
    let built = ide_ui_agent::probe::timeline(&tab).built();
    append(&tab, CHUNK);
    let appended = began.elapsed();
    ide_ui_agent::probe::timeline(&tab).settle();
    let elapsed = began.elapsed();
    let done = {
        let mut bench = bench.borrow_mut();
        if elapsed > bench.slowest.0 {
            bench.slowest = (
                elapsed,
                appended,
                elapsed - appended,
                ide_ui_agent::probe::timeline(&tab).built() - built,
            );
        }
        bench.times.push(elapsed);
        bench.times.len() == 160
    };
    if done {
        finish_samples(bench);
    } else {
        // The gap is a stream's pace between updates, part of what is measured, so no state ends it.
        helpers::after(SAMPLE_GAP, move || sample(bench));
    }
}

fn finish_samples(bench: Bench) {
    let (tab, bytes, first) = current(&bench);
    let (view, mut times, before, slowest) = {
        let mut bench = bench.borrow_mut();
        let data = (
            bench.view.take().expect("answer"),
            std::mem::take(&mut bench.times),
            bench.before,
            bench.slowest,
        );
        bench.slowest = (Duration::ZERO, Duration::ZERO, Duration::ZERO, 0);
        data
    };
    let reused = ide_ui_agent::probe::timeline(&tab)
        .streaming_text()
        .is_some_and(|current| std::ptr::eq(&*current, &*view));
    let built = ide_ui_agent::probe::timeline(&tab).built() - before;
    check(
        "streaming keeps its native view and text selection",
        reused && view.selectedRange() == NSRange::new(0, 3),
        format!("{built} new cards"),
    );
    check(
        "streaming builds only visible cards",
        built < 32,
        format!("{built} cards during 160 updates"),
    );
    times.sort();
    record_updates(&tab, bytes, &times);
    let p95 = times[times.len() * 95 / 100];
    check(
        "streaming avoids long main-thread stalls",
        slowest.0 < super::snappy::limit(Duration::from_millis(100)),
        format!("slowest update {:.2} ms", slowest.0.as_secs_f64() * 1000.0),
    );
    check(
        "streaming updates stay within a frame at p95",
        p95 < super::snappy::limit(Duration::from_millis(8)),
        format!(
            "{} rows, ~{} KB answer: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms (update {:.2}, layout {:.2}, {} cards)",
            ide_ui_agent::probe::timeline(&tab).count(),
            bytes / 1000,
            times[80].as_secs_f64() * 1000.0,
            p95.as_secs_f64() * 1000.0,
            slowest.0.as_secs_f64() * 1000.0,
            slowest.1.as_secs_f64() * 1000.0,
            slowest.2.as_secs_f64() * 1000.0,
            slowest.3,
        ),
    );
    let result = comparison(&tab, &view);
    let height_error = ide_ui_agent::probe::timeline(&tab).height_discrepancy();
    check(
        "visible row heights match the delegate",
        height_error < 2.0,
        format!("{height_error:.2} points difference"),
    );
    check(
        "streamed text remains complete",
        result.is_ok(),
        result
            .err()
            .unwrap_or_else(|| "full-render comparison after 160 updates".into()),
    );
    let thread = tab.view_snapshot();
    if let Some(ide_thread::Entry {
        kind: ide_thread::EntryKind::AgentMessage(message),
        ..
    }) = thread.entries(&ide_thread::Lane::Main).last().map(|entry| &**entry)
    {
        let expected = ide_ui_agent::probe::answer_height(view.mtm(), &message.markdown, view.frame().size.width);
        let height = view.intrinsicContentSize().height;
        check(
            "streaming keeps the full render's height",
            (height - expected).abs() < 2.0,
            format!("{height} / {expected}, width {}", view.frame().size.width),
        );
    }
    // The next case streams on into the same answer after the first of a tab.
    if !first {
        finish_answer(&tab, &view);
    }
    let done = {
        let mut bench = bench.borrow_mut();
        bench.case += 1;
        bench.case == 4
    };
    helpers::next_turn(move || {
        if !done {
            return prepare_case(bench);
        }
        finish_benchmark(&bench);
    });
}

/// Finishes the answer streaming in `tab`, whose text `view` shows: its card takes that text over, in one step within a
/// frame, instead of rendering and laying out all of it again.
fn finish_answer(tab: &AgentTab, view: &NSTextView) {
    let kb = tab
        .view_snapshot()
        .entries(&ide_thread::Lane::Main)
        .last()
        .map_or(0, |entry| match &entry.kind {
            ide_thread::EntryKind::AgentMessage(message) => message.markdown.len() / 1024,
            _ => 0,
        });
    let began = Instant::now();
    ide_ui_agent::probe::tab(tab).feed(&frame(json!({"type":"content_block_stop", "index":0})));
    ide_ui_agent::probe::timeline(tab).settle();
    let took = began.elapsed();
    super::snappy::record(&format!("agent-perf: finishing an answer of {kb} KB"), &[took]);
    let kept = ide_ui_agent::probe::timeline(tab)
        .streaming_text()
        .is_some_and(|text| std::ptr::eq(&*text, view));
    check(
        "a finished answer's card keeps the streamed text",
        kept,
        format!("{kb} KB"),
    );
    let budget = super::snappy::budget();
    check(
        "E25: a finished answer's card is shown within a frame",
        took < budget,
        format!("{took:?} for {kb} KB, budget {budget:?}"),
    );
    let result = comparison(tab, view);
    check(
        "the finished answer matches a full render",
        result.is_ok(),
        result.err().unwrap_or_else(|| format!("{kb} KB")),
    );
}

/// Records the median and the 95th percentile of the sorted update `times` of a streaming answer of `bytes`.
fn record_updates(tab: &AgentTab, bytes: usize, times: &[Duration]) {
    let name = format!(
        "agent-perf: streaming update, {} rows, {} KB answer",
        ide_ui_agent::probe::timeline(tab).count(),
        bytes / 1000
    );
    super::snappy::record(&name, times);
    super::snappy::record(&format!("{name}, p95"), &[times[times.len() * 95 / 100]]);
}

fn finish_benchmark(bench: &Bench) {
    let tab = bench.borrow().tabs[2].clone();
    tab.select();
    ide_ui_agent::probe::timeline(&tab).scroll_to_end();
    ide_ui_agent::probe::timeline(&tab).settle();
    let text = ide_ui_agent::probe::timeline(&tab).streaming_text();
    check(
        "a selected background tab catches up",
        text.is_some_and(|text| text.string().to_string().contains("background text")),
        "latest model is rendered on selection",
    );
    if let Some(window) = tab.root().window() {
        snapshot(&window, NAME);
    }
    finish(NAME);
}
