use super::*;
use ide_suggest::Kind;

fn candidate(text: &str) -> Candidate {
    Candidate {
        text: text.into(),
        description: None,
        kind: Kind::Subcommand,
    }
}

#[test]
fn the_word_finds_its_starts_first_and_scattered_letters_after() {
    let every = vec![candidate("checkout"), candidate("cherry-pick"), candidate("commit")];
    let completion = Completion {
        start: 4,
        word: "cmt".into(),
        candidates: Vec::new(),
        ..Completion::default()
    };
    assert_eq!(
        merge(&completion, &every)
            .iter()
            .map(|c| c.text.as_str())
            .collect::<Vec<_>>(),
        ["commit"]
    );
    let typed = Completion {
        word: "ch".into(),
        candidates: vec![candidate("checkout"), candidate("cherry-pick")],
        ..completion
    };
    assert_eq!(merge(&typed, &every).len(), 2);
    assert_eq!(shared_start(&["checkout", "cherry-pick"]), "che");
}

fn completion(start: usize, word: &str, names: &[&str]) -> Completion {
    Completion {
        start,
        word: word.into(),
        candidates: names.iter().map(|name| candidate(name)).collect(),
        ..Completion::default()
    }
}

#[test]
fn voiceover_reads_the_candidate_and_what_it_does_when_it_says() {
    assert_eq!(spoken("checkout", "Switch branches"), "checkout, Switch branches");
    assert_eq!(spoken("checkout", ""), "checkout");
}

#[test]
fn the_prompt_gets_only_the_rest_of_a_word_that_goes_on_and_deletes_one_that_changes() {
    assert_eq!(typed_keys("git ch", "git checkout ", 4), "eckout ");
    assert_eq!(typed_keys("git cmt", "git commit ", 4), "\x7f\x7f\x7fcommit ");
    assert_eq!(
        typed_keys("git äb", "git x", 4),
        "\x7f\x7fx",
        "a delete per character, not per byte"
    );
    assert_eq!(
        typed_keys("git a\u{308}b", "git x", 4),
        "\x7f\x7fx",
        "a mark goes with its character"
    );
    assert_eq!(typed_keys("ab", "abc", 10), "", "nothing past the line");
}

#[test]
fn the_word_widens_as_far_as_the_candidates_agree() {
    let branches = completion(4, "ch", &["checkout", "cherry-pick"]);
    assert_eq!(
        widened(&branches, "git ch").as_deref(),
        Some("git che"),
        "no space after a part"
    );
    let folders = completion(4, "s", &["src/main.rs", "src/lib.rs"]);
    assert_eq!(
        widened(&folders, "cat s").as_deref(),
        Some("cat src/"),
        "open after a folder"
    );
    let options = completion(3, "--c", &["--color=always", "--color=never"]);
    assert_eq!(
        widened(&options, "ls --c").as_deref(),
        Some("ls --color="),
        "open after ="
    );
    let agreed = completion(4, "che", &["checkout", "cherry-pick"]);
    assert_eq!(widened(&agreed, "git che"), None, "nothing beyond the word");
    assert_eq!(widened(&completion(0, "", &[]), ""), None);
}

#[test]
fn arrows_tab_return_and_escape_drive_the_menu_and_other_keys_pass() {
    assert_eq!(menu_key(125, false, false), Some(MenuKey::Step(true)));
    assert_eq!(menu_key(126, false, false), Some(MenuKey::Step(false)));
    assert_eq!(menu_key(48, false, false), Some(MenuKey::Step(true)));
    assert_eq!(menu_key(48, true, false), Some(MenuKey::Step(false)));
    assert_eq!(menu_key(36, false, false), Some(MenuKey::Choose));
    assert_eq!(menu_key(76, false, false), Some(MenuKey::Choose));
    assert_eq!(menu_key(124, false, true), Some(MenuKey::Choose));
    assert_eq!(
        menu_key(124, false, false),
        None,
        "→ inside the line moves the insertion point"
    );
    assert_eq!(menu_key(53, false, false), Some(MenuKey::Close));
    assert_eq!(menu_key(0, false, false), None);
}

#[test]
fn the_selection_goes_round_at_either_end() {
    assert_eq!(stepped(0, 3, true), 1);
    assert_eq!(stepped(2, 3, true), 0);
    assert_eq!(stepped(0, 3, false), 2);
    assert_eq!(stepped(0, 0, true), 0, "an empty list keeps the first");
}

#[test]
fn as_many_rows_show_as_fit_and_always_one() {
    assert_eq!(rows_that_fit(1000.0), SHOWN);
    assert_eq!(rows_that_fit(2.0 * PADDING + 3.0 * ROW_HEIGHT), 3);
    assert_eq!(rows_that_fit(2.0 * PADDING + 3.0 * ROW_HEIGHT - 1.0), 2);
    assert_eq!(rows_that_fit(10.0), 1);
}

#[test]
fn over_the_field_the_menu_sits_at_the_top_as_wide_as_its_text() {
    let bounds = NSSize::new(800.0, 600.0);
    let (frame, gap) = menu_frame(bounds, None, false, 3, (100.0, 50.0));
    assert_eq!(gap, GAP);
    let height = 2.0 * PADDING + 3.0 * ROW_HEIGHT;
    let width = 2.0 * (PADDING + TEXT_X) + 100.0 + GAP + 50.0;
    assert_eq!(
        frame,
        NSRect::new(
            NSPoint::new(PADDING, 600.0 - height - ABOVE_FIELD),
            NSSize::new(width, height)
        )
    );
    let (narrow, gap) = menu_frame(bounds, None, false, 1, (20.0, 0.0));
    assert_eq!(
        (narrow.size.width, gap),
        (NARROWEST, 0.0),
        "no gap without descriptions"
    );
    let (squeezed, _) = menu_frame(NSSize::new(100.0, 600.0), None, false, 1, (300.0, 0.0));
    assert_eq!(squeezed.size.width, 100.0 - 2.0 * PADDING);
    let word = NSRect::new(NSPoint::new(200.0, 300.0), NSSize::new(8.0, 16.0));
    let (field, _) = menu_frame(bounds, Some(word), false, 3, (100.0, 50.0));
    assert_eq!(
        field.origin,
        NSPoint::new(200.0 - PADDING - TEXT_X, 600.0 - height - ABOVE_FIELD)
    );
}

#[test]
fn at_the_prompt_the_menu_sits_above_the_word_or_below_it_and_stays_inside_the_view() {
    let bounds = NSSize::new(800.0, 600.0);
    let height = 2.0 * PADDING + 3.0 * ROW_HEIGHT;
    let cell = |x: f64, y: f64| Some(NSRect::new(NSPoint::new(x, y), NSSize::new(8.0, 16.0)));
    let (above, _) = menu_frame(bounds, cell(200.0, 300.0), true, 3, (100.0, 50.0));
    assert_eq!(above.origin, NSPoint::new(188.0, 300.0 - height - ABOVE_FIELD));
    let (below, _) = menu_frame(bounds, cell(200.0, 20.0), true, 3, (100.0, 50.0));
    assert_eq!(below.origin.y, 20.0 + 16.0 + ABOVE_FIELD, "no room above");
    let (right, _) = menu_frame(bounds, cell(790.0, 300.0), true, 3, (100.0, 50.0));
    assert_eq!(
        right.origin.x + right.size.width,
        800.0 - PADDING,
        "kept inside the right edge"
    );
    let (left, _) = menu_frame(bounds, cell(2.0, 300.0), true, 3, (100.0, 50.0));
    assert_eq!(left.origin.x, PADDING, "kept inside the left edge");
}

#[test]
fn the_faint_rest_is_what_the_selected_candidate_adds() {
    assert_eq!(ghost_rest(Some("git checkout"), "git ch"), Some("eckout"));
    assert_eq!(ghost_rest(Some("git ch"), "git ch"), None);
    assert_eq!(ghost_rest(Some("ls"), "git"), None);
    assert_eq!(ghost_rest(None, "git"), None);
}
