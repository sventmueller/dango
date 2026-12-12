use super::*;

#[test]
fn the_status_gives_way_to_the_prompt_lines_text() {
    assert_eq!(status_fit(400.0, 300.0, 200.0), StatusFit::Whole);
    assert_eq!(status_fit(250.0, 300.0, 200.0), StatusFit::Cut(150.0));
    assert_eq!(status_fit(150.0, 300.0, 200.0), StatusFit::Left);
    assert_eq!(status_fit(-40.0, 300.0, 200.0), StatusFit::Left);
}

#[test]
fn a_point_finds_its_line_below_the_inset_and_none_above() {
    assert_eq!(line_at(INSET_Y, 16.0), Some(0));
    assert_eq!(line_at(INSET_Y + 15.9, 16.0), Some(0));
    assert_eq!(line_at(INSET_Y + 16.0, 16.0), Some(1));
    assert_eq!(line_at(INSET_Y + 40.0, 16.0), Some(2));
    assert_eq!(line_at(INSET_Y - 1.0, 16.0), None);
}

#[test]
fn the_header_shows_the_heading_and_then_its_status() {
    assert_eq!(heading_text("$ make", &[]), "$ make");
    let parts = ["✗ 2".to_string(), "3 s".to_string()];
    assert_eq!(heading_text("$ make", &parts), "$ make   ✗ 2 · 3 s");
}

#[test]
fn the_header_spans_the_first_line_but_the_scrollbar_and_the_rule_lies_under_it() {
    let (frame, rule) = header_frames(400.0, 16.0);
    let height = INSET_Y + 16.0;
    assert_eq!(
        frame,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(400.0 - RIGHT, height))
    );
    assert_eq!(
        rule,
        NSRect::new(NSPoint::new(0.0, height), NSSize::new(400.0 - RIGHT, 1.0))
    );
    let (narrow, rule) = header_frames(RIGHT / 2.0, 16.0);
    assert_eq!((narrow.size.width, rule.size.width), (0.0, 0.0), "never negative");
}

#[test]
fn a_folded_blocks_line_counts_its_hidden_lines_at_the_right() {
    let text = chip_text(12);
    assert!(
        text.starts_with(' ') && text.ends_with(' ') && text.contains("12"),
        "{text}"
    );
    let origin = chip_origin(400.0, NSSize::new(100.0, 12.0), 50.0, 16.0);
    assert_eq!(origin, NSPoint::new(400.0 - RIGHT - 104.0, 52.0), "centred on the line");
    assert_eq!(
        chip_origin(50.0, NSSize::new(100.0, 20.0), 50.0, 16.0).x,
        0.0,
        "kept on the view"
    );
}

#[test]
fn the_bar_puts_the_start_time_after_the_first_two_parts() {
    let parts = |list: &[&str]| list.iter().map(|part| part.to_string()).collect::<Vec<_>>();
    assert_eq!(
        bar_status(parts(&["✓", "2 s", "~/src"]), Some("12:00".into())),
        "✓ · 2 s · 12:00 · ~/src"
    );
    assert_eq!(bar_status(parts(&["running"]), Some("12:00".into())), "running · 12:00");
    assert_eq!(bar_status(parts(&["✓", "2 s"]), None), "✓ · 2 s");
    assert_eq!(bar_status(Vec::new(), None), "");
}

#[test]
fn the_fold_button_offers_the_opposite_of_what_shows() {
    assert_eq!(fold_look(true), ("chevron.down", t("Ausgabe ausklappen")));
    assert_eq!(fold_look(false), ("chevron.up", t("Ausgabe einklappen")));
}

#[test]
fn the_status_has_the_room_right_of_the_typed_command() {
    assert_eq!(
        status_room(None, "$ make", 8.0, 500.0),
        500.0,
        "no prompt line in sight"
    );
    assert_eq!(
        status_room(Some(3), "$ make", 8.0, 500.0),
        500.0 - RIGHT - (INSET_X + 6.0 * 8.0) - 8.0
    );
    assert_eq!(
        status_room(Some(3), "äöü", 10.0, 500.0),
        500.0 - RIGHT - (INSET_X + 30.0) - 10.0,
        "characters, not bytes"
    );
}

#[test]
fn the_bar_sits_at_the_right_of_its_line_and_below_the_header() {
    let size = NSSize::new(120.0, 24.0);
    assert_eq!(
        bar_frame(400.0, size, 80.0, 0.0),
        NSRect::new(NSPoint::new(400.0 - RIGHT - 120.0, 80.0), size)
    );
    assert_eq!(
        bar_frame(400.0, size, 10.0, 22.0).origin.y,
        24.0,
        "pushed below the header"
    );
    assert_eq!(bar_frame(100.0, size, 80.0, 0.0).origin.x, 0.0, "kept on the view");
}
