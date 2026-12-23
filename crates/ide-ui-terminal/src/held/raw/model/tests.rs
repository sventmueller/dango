use super::*;

fn typed(text: &str, room: usize, open: bool) -> TypedLine {
    TypedLine {
        text: text.into(),
        room,
        open,
        start_column: 2,
        rows_up: 0,
    }
}

const AT: Point = Point { line: 3, column: 5 };

fn key(code: u16, plain: &str, control: bool) -> PromptKey<'_> {
    PromptKey { code, plain, control }
}

#[test]
fn the_next_word_keeps_the_spaces_before_it() {
    assert_eq!(next_word("ommit -m x"), "ommit");
    assert_eq!(next_word(" -m x"), " -m");
    assert_eq!(next_word("x"), "x");
    assert_eq!(next_word(""), "");
}

#[test]
fn a_suggestion_shows_the_rest_of_the_line_as_far_as_there_is_room() {
    let line = typed("git c", 6, true);
    let ghost = Ghost::of(&line, AT, "git commit -m x\nmore", true).unwrap();
    assert_eq!((ghost.shown.as_str(), ghost.rest.as_str()), ("ommit ", "ommit -m x"));
    assert!(ghost.is_for(&line, AT));
    assert!(!ghost.is_for(&typed("git co", 5, true), AT));
    assert!(!ghost.is_for(&line, Point { line: 4, ..AT }), "the screen scrolled");
    let edge = Ghost::of(&typed("git c", 6, false), AT, "git commit", true).unwrap();
    assert_eq!(edge.shown, "ommit");
    assert_eq!(Ghost::of(&typed("git c", 1, false), AT, "git commit", true), None);
    assert_eq!(Ghost::of(&line, AT, "git c", true), None, "nothing is left to suggest");
    assert_eq!(Ghost::of(&line, AT, "cargo", true), None);
}

#[test]
fn keys_take_the_suggestion_whole_or_by_words_and_tab_only_where_it_is_sure() {
    let sure = Ghost::of(&typed("git c", 20, true), AT, "git commit -m x", true).unwrap();
    for whole in [
        key(124, "", false),
        key(119, "", false),
        key(3, "f", true),
        key(14, "e", true),
    ] {
        assert_eq!(sure.taken_by(whole), Some("ommit -m x"), "{whole:?}");
    }
    assert_eq!(sure.taken_by(key(124, "", true)), Some("ommit"));
    assert_eq!(sure.taken_by(key(48, "\t", false)), Some("ommit -m x"));
    assert_eq!(sure.taken_by(key(3, "f", false)), None, "it types an f");
    let one_of_several = Ghost { sure: false, ..sure };
    assert_eq!(one_of_several.taken_by(key(48, "\t", false)), None);
}

#[test]
fn a_menu_the_user_closed_stays_closed_for_its_word() {
    let mut dismissed = Dismissed::default();
    assert!(dismissed.opens("git ch", true));
    dismissed.close("git ch");
    assert!(!dismissed.opens("git che", true));
    assert!(!dismissed.opens("git checkout ", true), "no word is typed yet");
    assert!(dismissed.opens("git checkout m", true), "the next word");
    dismissed.close("git ch");
    assert!(!dismissed.opens("git ", true));
    assert!(dismissed.opens("git c", true), "the word was deleted and begun anew");
    assert!(!dismissed.opens("g", false));
}

#[test]
fn keys_mean_the_line_until_the_selection_moved_and_the_candidate_after() {
    let plain = |code, moved| AutoMenuKey::of(code, false, false, moved);
    assert_eq!(plain(36, false), AutoMenuKey::RunLine);
    assert_eq!(plain(36, true), AutoMenuKey::TakeCandidate);
    assert_eq!(plain(53, false), AutoMenuKey::Dismiss);
    assert_eq!(
        plain(48, false),
        AutoMenuKey::TakeSuggestion {
            otherwise: Otherwise::TakeCandidate
        }
    );
    assert_eq!(plain(48, true), AutoMenuKey::TakeCandidate);
    assert_eq!(
        plain(124, false),
        AutoMenuKey::TakeSuggestion {
            otherwise: Otherwise::Menu
        }
    );
    assert_eq!(plain(124, true), AutoMenuKey::Menu);
    assert_eq!(plain(125, false), AutoMenuKey::Menu);
    assert_eq!(AutoMenuKey::of(48, true, false, false), AutoMenuKey::Menu);
    assert_eq!(AutoMenuKey::of(36, false, true, false), AutoMenuKey::Pass);
}
