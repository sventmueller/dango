use ide_vt::Event as TermEvent;

use super::*;

fn names(events: &[TermEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| match event {
            TermEvent::Title(Some(title)) => format!("title {title}"),
            TermEvent::Title(None) => "reset".to_string(),
            TermEvent::Bell => "bell".to_string(),
            TermEvent::ClipboardStore(target, text) => format!("store {:?} {text}", clipboard(*target)),
            TermEvent::ClipboardLoad(target, _) => format!("load {:?}", clipboard(*target)),
            _ => "other".to_string(),
        })
        .collect()
}

fn store(target: u8, text: &str) -> TermEvent {
    TermEvent::ClipboardStore(target, text.to_string())
}

#[test]
fn one_read_keeps_the_first_bell_the_last_title_and_the_last_write_to_each_clipboard() {
    let reported = vec![
        TermEvent::Bell,
        TermEvent::Title(Some("one".into())),
        store(b'c', "a"),
        TermEvent::Reply(b"x".to_vec()),
        TermEvent::Bell,
        store(b's', "s"),
        TermEvent::Title(None),
        TermEvent::Title(Some("two".into())),
        store(b'c', "b"),
        TermEvent::Bell,
    ];
    assert_eq!(
        names(&coalesce(reported)),
        ["bell", "other", "store Selection s", "title two", "store Clipboard b"]
    );
    assert_eq!(names(&coalesce(vec![TermEvent::Title(None)])), ["reset"]);
}

#[test]
fn writes_to_a_clipboard_all_stay_when_the_program_also_reads_one() {
    let reported = vec![
        store(b'c', "a"),
        TermEvent::ClipboardLoad(b'c', "\x07"),
        store(b'c', "b"),
    ];
    assert_eq!(
        names(&coalesce(reported)),
        ["store Clipboard a", "load Clipboard", "store Clipboard b"]
    );
}

/// A renderer that only counts what it is told.
#[derive(Default)]
struct Told(std::sync::atomic::AtomicUsize);

impl crate::frames::FrameSink for Told {
    fn frame_ready(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

/// A reader whose output the test hands it, and what a renderer takes from it.
fn reader() -> (Reader, crate::shared::FrameSource) {
    let options = crate::Options::new("/");
    let launch = crate::pty::Launch {
        program: "/bin/cat".into(),
        args: Vec::new(),
        cwd: "/".into(),
        env: std::collections::HashMap::new(),
    };
    let size = libc::winsize {
        ws_row: 24,
        ws_col: 80,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    let pty = crate::pty::spawn(&launch, &size).expect("cat starts");
    let terminal = ide_vt::Terminal::new(ide_vt::Size { columns: 20, lines: 1 }, 0);
    let shared = Arc::new(Shared::new(terminal, &options, Box::new(|_| ())));
    let poller = Arc::new(Poller::new().expect("a poller"));
    let generation = shared.publisher.set_sink(Some(Arc::new(Told::default())));
    let source = crate::shared::FrameSource {
        shared: Arc::clone(&shared),
        poller: Arc::clone(&poller),
        generation,
    };
    let (_, inbox) = std::sync::mpsc::channel();
    let reader = Reader::new(pty, shared, inbox, poller);
    reader.shared.publish();
    source.take().expect("the first frame");
    (reader, source)
}

/// The line of the frame the renderer has not taken yet, if there is one.
fn drawn(source: &crate::shared::FrameSource) -> Option<String> {
    source
        .take()
        .map(|frame| frame.visible_text().concat().trim_end().to_string())
}

/// Puts the start of the running update so far back that it held the screen as long as one may.
fn let_time_run_out(reader: &Reader) {
    let long_ago = Instant::now().checked_sub(SYNC_TIMEOUT).expect("a later clock");
    reader.shared.own.lock().sync_since = Some(long_ago);
}

/// Lets the running update hold the screen however slowly the test runs.
fn let_it_last(reader: &Reader) {
    reader.shared.own.lock().sync_since = Some(Instant::now() + std::time::Duration::from_secs(3600));
}

#[test]
fn output_waiting_to_be_shown_does_not_show_amid_an_update_that_began_after_it() {
    let (mut reader, source) = reader();
    reader.consume(b"whole", false);
    assert!(reader.show_by.is_some());
    reader.consume(b"\x1b[?2026h\rhalf ", false);
    assert_eq!(reader.show_by, None);
    let_it_last(&reader);
    reader.show();
    reader.serve_timers();
    assert_eq!(drawn(&source), None);
    reader.consume(b"done\x1b[?2026l", true);
    assert_eq!(drawn(&source).as_deref(), Some("half done"));
}

#[test]
fn a_frame_asked_for_amid_an_update_is_built_at_its_end() {
    let (mut reader, source) = reader();
    reader.consume(b"one", true);
    reader.consume(b" two", true);
    reader.consume(b"\x1b[?2026h\rhalf", true);
    let_it_last(&reader);
    assert_eq!(drawn(&source).as_deref(), Some("one"), "which asks for the next");
    reader.serve_timers();
    assert_eq!(drawn(&source), None);
    reader.consume(b" done\x1b[?2026l", true);
    assert_eq!(drawn(&source).as_deref(), Some("half done"));
    reader.serve_timers();
    assert_eq!(drawn(&source), None, "one frame answers it");
}

#[test]
fn an_update_ending_in_a_batch_that_begins_the_next_shows_and_the_next_has_its_own_time() {
    let (mut reader, source) = reader();
    reader.consume(b"\x1b[?2026hfirst", true);
    let_time_run_out(&reader);
    let before = reader.shared.own.lock().sync_since;
    reader.consume(b" one\x1b[?2026l\x1b[?2026h\r\x1b[Ksecond", true);
    assert_eq!(drawn(&source).as_deref(), Some("first one"));
    assert!(reader.shared.own.lock().sync_since > before);
    let_it_last(&reader);
    reader.serve_timers();
    assert_eq!(drawn(&source), None);

    reader.consume(b" one\x1b[?20", true);
    reader.consume(b"26l\x1b[?2026h\r\x1b[Kthird", true);
    assert_eq!(drawn(&source).as_deref(), Some("second one"), "a sequence cut in two");

    let_time_run_out(&reader);
    reader.serve_timers();
    assert_eq!(
        drawn(&source).as_deref(),
        Some("third"),
        "an update that never ends shows in time"
    );
}

#[test]
fn a_batch_is_cut_only_where_an_update_follows_a_whole_frame() {
    let cut = |tail: &[u8], bytes: &[u8]| whole_frame(tail, bytes);
    assert_eq!(cut(b"", b"a\x1b[?2026lb"), 0);
    assert_eq!(cut(b"", b"\x1b[?2026ha\x1b[?2026l"), 0);
    assert_eq!(cut(b"", b"a\x1b[?2026l\x1b[1mb\x1b[?2026hc"), 9);
    assert_eq!(cut(b"", b"\x1b[?2026l\x1b[?2026h\x1b[?2026l\x1b[?2026h"), 24);
    assert_eq!(cut(b"x\x1b[?202", b"6l\x1b[?2026h"), 2);
    let mut tail = Vec::new();
    for byte in b"ab\x1b[?2026" {
        keep_tail(&mut tail, &[*byte]);
    }
    assert_eq!(tail, b"\x1b[?2026");
}
