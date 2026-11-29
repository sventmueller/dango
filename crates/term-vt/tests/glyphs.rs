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
