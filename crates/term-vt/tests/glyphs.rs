//! The Glyph Protocol in the terminal (E27, F221): support, queries, registrations with the order of their reasons,
//! clearing, the session's glossary and a full reset.

#![allow(clippy::unwrap_used, reason = "test helpers, which allow-unwrap-in-tests misses")]

use term_vt::{Event, Size, Terminal};

fn terminal() -> Terminal {
    Terminal::new(Size { columns: 20, lines: 5 }, 100)
}

fn replies(terminal: &mut Terminal) -> Vec<String> {
    terminal
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            Event::Reply(bytes) => Some(String::from_utf8(bytes).unwrap()),
            _ => None,
        })
        .collect()
}

fn send(terminal: &mut Terminal, body: &str) -> Vec<String> {
    terminal.advance(format!("\x1b_25a1;{body}\x1b\\").as_bytes());
    replies(terminal)
}

const SQUARE: &str = "fill=nonzero,fg:M2 2h20v20H2z";

#[test]
fn support_names_the_formats_and_comes_before_da1() {
    let mut terminal = terminal();
    terminal.advance(b"\x1b_25a1;s\x1b\\\x1b[c");
    assert_eq!(
        replies(&mut terminal),
        vec![
            "\x1b_25a1;s;fmt=vg,glyf,colrv0,colrv1\x1b\\".to_string(),
            "\x1b[?62;4;22c".to_string()
        ]
    );
    assert!(send(&mut terminal, "x").is_empty(), "an unknown verb goes unanswered");
    terminal.advance(b"\x1b_25a1s\x1b\\");
    assert!(
        replies(&mut terminal).is_empty(),
        "not the protocol without its semicolon"
    );
}

#[test]
fn a_registration_answers_shows_in_queries_and_clears() {
    let mut terminal = terminal();
    assert_eq!(
        send(&mut terminal, &format!("r;cp=100000;fmt=vg;vb=0,0,24,24;{SQUARE}")),
        vec!["\x1b_25a1;r;cp=100000;status=0\x1b\\"]
    );
    assert_eq!(terminal.glossary().len(), 1);
    assert_eq!(
        send(&mut terminal, "q;cp=100000"),
        vec!["\x1b_25a1;q;cp=100000;status=glossary\x1b\\"]
    );
    assert_eq!(
        send(&mut terminal, "q;cp=100001"),
        vec!["\x1b_25a1;q;cp=100001;status=\x1b\\"]
    );
    assert_eq!(
        send(&mut terminal, "q;cp=41"),
        vec!["\x1b_25a1;q;cp=41;reason=unknown\x1b\\"],
        "no loader to ask"
    );
    assert_eq!(
        send(&mut terminal, "q;cp=d800"),
        vec!["\x1b_25a1;q;reason=malformed_query\x1b\\"]
    );
    assert_eq!(
        send(&mut terminal, "q;grapheme=1F468,200d"),
        vec!["\x1b_25a1;q;grapheme=1f468,200d;reason=unsupported\x1b\\"]
    );
    assert_eq!(
        send(&mut terminal, "c;cp=100000"),
        vec!["\x1b_25a1;c;cp=100000;status=0\x1b\\"]
    );
    assert!(terminal.glossary().is_empty());
    assert_eq!(
        send(&mut terminal, "c;cp=e0a0"),
        vec!["\x1b_25a1;c;cp=e0a0;status=1;reason=out_of_namespace\x1b\\"]
    );
    assert_eq!(send(&mut terminal, "c"), vec!["\x1b_25a1;c;status=0\x1b\\"]);
}

#[test]
fn reasons_come_in_the_order_the_protocol_gives() {
    let mut terminal = terminal();
    let reason = |terminal: &mut Terminal, body: &str| {
        let reply = send(terminal, body).pop().unwrap_or_default();
        reply
            .split("reason=")
            .nth(1)
            .unwrap_or("")
            .trim_end_matches("\x1b\\")
            .to_string()
    };
    assert_eq!(
        reason(&mut terminal, "r;cp=e0a0;fmt=bitmap;width=3;AAAA"),
        "out_of_namespace"
    );
    assert_eq!(
        reason(&mut terminal, "r;cp=100000;fmt=bitmap;width=3;AAAA"),
        "unsupported_format"
    );
    assert_eq!(
        reason(&mut terminal, "r;cp=100000;fmt=glyf;width=3;AAAA"),
        "malformed_payload"
    );
    let big = "A".repeat(43_696);
    assert_eq!(
        reason(&mut terminal, &format!("r;cp=100000;fmt=glyf;{big}")),
        "payload_too_large"
    );
    assert_eq!(
        reason(&mut terminal, "r;cp=100000;fmt=glyf;//8="),
        "composite_unsupported"
    );
    assert_eq!(
        reason(
            &mut terminal,
            "r;cp=100000;fmt=vg;vb=0,0,24,24;align=center,baseline;M0 0"
        ),
        "malformed_payload"
    );
    assert_eq!(
        reason(
            &mut terminal,
            "r;cp=100000;fmt=vg;vb=0,0,24,24;fill=nonzero,fg:M0 0L999 0"
        ),
        "outline_too_large"
    );
}

#[test]
fn reply_levels_silence_successes_or_everything_and_reset_clears_the_glossary() {
    let mut terminal = terminal();
    assert!(
        send(
            &mut terminal,
            &format!("r;cp=100000;fmt=vg;vb=0,0,24,24;reply=2;{SQUARE}")
        )
        .is_empty()
    );
    assert!(send(&mut terminal, "r;cp=e0a0;fmt=vg;vb=0,0,24,24;reply=0;M0 0").is_empty());
    assert_eq!(
        send(&mut terminal, "r;cp=e0a0;fmt=vg;vb=0,0,24,24;reply=2;M0 0").len(),
        1
    );
    assert_eq!(terminal.glossary().len(), 1);
    terminal.advance(b"\x1bc");
    assert!(terminal.glossary().is_empty());
}

#[test]
fn each_session_keeps_its_own_glossary() {
    let (mut one, mut other) = (terminal(), terminal());
    send(&mut one, &format!("r;cp=100000;fmt=vg;vb=0,0,24,24;{SQUARE}"));
    assert_eq!(one.glossary().len(), 1);
    assert!(other.glossary().is_empty());
    assert_eq!(
        send(&mut other, "q;cp=100000"),
        vec!["\x1b_25a1;q;cp=100000;status=\x1b\\"]
    );
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | u32::from(b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(TABLE[usize::try_from(n >> (18 - 6 * i) & 63).unwrap()]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// A `colrv1` container of one empty outline whose base glyph paints `groups` times the same `layers` layers, each
/// the outline filled with one linear gradient of `stops` stops in the foreground, all sharing one colour line.
fn gradients(groups: u8, layers: u8, stops: u16) -> Vec<u8> {
    let mut colr = vec![0, 1, 0, 0];
    colr.extend([0; 10]);
    colr.extend(34u32.to_be_bytes());
    colr.extend(50u32.to_be_bytes());
    colr.extend([0; 12]);
    colr.extend(1u32.to_be_bytes());
    colr.extend([0, 0]);
    colr.extend(10u32.to_be_bytes());
    colr.extend([1, groups, 0, 0, 0, 0]);
    // The layer list: `groups` entries for the group, then `layers` for the glyph, then those two paints, the
    // gradient and its colour line.
    let entries = u32::from(groups) + u32::from(layers);
    let paints = 4 + 4 * entries;
    colr.extend(entries.to_be_bytes());
    for entry in 0..entries {
        let paint = if entry < u32::from(groups) { paints } else { paints + 6 };
        colr.extend(paint.to_be_bytes());
    }
    colr.extend([1, layers]);
    colr.extend(u32::from(groups).to_be_bytes());
    colr.extend([10, 0, 0, 6, 0, 0]);
    colr.extend([4, 0, 0, 16]);
    for coordinate in [0i16, 0, 100, 0, 0, 100] {
        colr.extend(coordinate.to_be_bytes());
    }
    colr.push(0);
    colr.extend(stops.to_be_bytes());
    for stop in 0..u32::from(stops) {
        let offset = u16::try_from(stop * 0x4000 / u32::from(stops)).unwrap();
        colr.extend(offset.to_be_bytes());
        colr.extend([0xff, 0xff, 0x40, 0]);
    }
    let mut container = vec![0, 1, 0, 0];
    container.extend(u16::try_from(colr.len()).unwrap().to_be_bytes());
    container.extend(colr);
    container.extend([0, 0]);
    container
}

#[test]
fn colour_stops_past_the_budget_refuse_a_registration_however_few_bytes_they_take() {
    let mut terminal = terminal();
    let mut register = |layers| {
        let payload = base64(&gradients(1, layers, 1000));
        send(&mut terminal, &format!("r;cp=100000;fmt=colrv1;{payload}"))
    };
    assert_eq!(register(4), vec!["\x1b_25a1;r;cp=100000;status=0\x1b\\"]);
    assert_eq!(
        register(5),
        vec!["\x1b_25a1;r;cp=100000;status=1;reason=outline_too_large\x1b\\"],
        "one colour line of a thousand stops, painted by five gradients"
    );
}

#[test]
fn a_session_keeps_its_glyphs_within_a_budget_and_clearing_makes_room() {
    let mut terminal = terminal();
    let payload = base64(&gradients(4, 255, 4));
    let register = |terminal: &mut Terminal, cp: u32| {
        send(terminal, &format!("r;cp={cp:x};fmt=colrv1;{payload}"))
            .pop()
            .unwrap_or_default()
    };
    let full = (0x10_0000..=0x10_03ff).find(|&cp| {
        let reply = register(&mut terminal, cp);
        assert!(
            reply.contains("status=0") || reply.contains("reason=no_space"),
            "{reply:?}"
        );
        reply.contains("reason=no_space")
    });
    let full = full.expect("the budget ran out before the block did");
    assert!(full > 0x10_0000 + 64, "{full:x}: dozens of the largest glyphs fit");
    assert!(
        register(&mut terminal, full - 1).contains("status=0"),
        "replacing one frees its room"
    );
    send(&mut terminal, "c;cp=100000");
    assert!(
        register(&mut terminal, full).contains("status=0"),
        "clearing one makes room"
    );
    assert!(register(&mut terminal, full + 1).contains("reason=no_space"));
    terminal.advance(b"\x1bc");
    assert!(
        register(&mut terminal, full + 1).contains("status=0"),
        "a reset empties the budget"
    );
}
