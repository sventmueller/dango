//! Vim as the editor drives it: its replacements go into the editor's own text one undo step per key, `u` takes the
//! editor's history back and Vim follows, and the system clipboard comes in before a key when it changed.

use super::tests::apply;
use super::*;

/// The editor around a Vim, as `crates/ide-ui-editor/src/vim.rs` drives it.
struct Editor {
    vim: Vim,
    text: String,
    undo: Vec<String>,
    clipboard: String,
    /// How often the clipboard changed, and the change Vim took last.
    changes: usize,
    taken: usize,
}

impl Editor {
    fn new(text: &str, shared: bool) -> Editor {
        let mut vim = Vim::new(text);
        vim.share_clipboard(shared);
        Editor {
            vim,
            text: text.to_string(),
            undo: Vec::new(),
            clipboard: String::new(),
            changes: 0,
            taken: 0,
        }
    }

    /// Something else puts `text` on the clipboard.
    fn copy(&mut self, text: &str) {
        self.clipboard = text.to_string();
        self.changes += 1;
    }

    /// Types `keys` and says what else the editor did for them.
    fn keys(&mut self, keys: &str) -> Vec<Effect> {
        let mut effects = Vec::new();
        for key in parse(keys) {
            if self.taken != self.changes {
                self.vim.set_clipboard(&self.clipboard);
                self.taken = self.changes;
            }
            let done = self.vim.key(key);
            if !done.replacements.is_empty() {
                self.undo.push(self.text.clone());
                self.text = apply(&self.text, false, &done.replacements).unwrap_or_else(|wrong| panic!("{wrong}"));
            }
            for effect in done.effects {
                match &effect {
                    Effect::Undo(count) => {
                        for _ in 0..*count {
                            self.text = self.undo.pop().unwrap_or_else(|| self.text.clone());
                        }
                        if let Some((line, column)) = self.vim.resync(&self.text) {
                            self.vim.set_cursor(line, column);
                        }
                    }
                    Effect::Copy(text) => {
                        self.copy(text);
                        self.taken = self.changes;
                    }
                    _ => {}
                }
                effects.push(effect);
            }
            assert_eq!(
                self.vim.text(),
                self.text,
                "Vim's copy and the editor's text part after {keys:?}"
            );
        }
        effects
    }
}

#[test]
fn a_substitution_reaches_the_editor_as_one_undo_step_and_the_copy_stays_in_step() {
    let mut editor = Editor::new("x x\ny x", false);
    editor.keys(":s#x#z#<Enter>");
    assert_eq!(editor.text, "z x\ny x");
    editor.keys("x");
    assert_eq!(editor.text, " x\ny x", "x deletes the character under Vim's cursor");
    let mut whole = Editor::new("x x\ny x", false);
    whole.keys(":%s#x#z#g<Enter>");
    assert_eq!(whole.text, "z z\ny z");
    whole.keys("u");
    assert_eq!(whole.text, "x x\ny x");
    let mut none = Editor::new("x x\ny x", false);
    assert_eq!(
        none.keys(":s/q/z/<Enter>"),
        [Effect::Note(Note::PatternNotFound("q".into()))]
    );
    assert_eq!(none.text, "x x\ny x");
}

#[test]
fn a_search_key_after_an_operator_is_not_supported_and_leaves_the_text() {
    for keys in ["dn", "dN", "d*", "d/", "d?"] {
        let mut editor = Editor::new("one two\n", false);
        assert_eq!(
            editor.keys(keys),
            [Effect::Note(Note::UnsupportedCommand(keys.into()))],
            "{keys}"
        );
        editor.keys("x");
        assert_eq!(editor.text, "ne two\n", "after {keys}");
    }
}

#[test]
fn a_search_opens_the_prompt_and_starts_no_macro() {
    let mut vim = Vim::new("one\ntwo");
    vim.keys("/");
    assert_eq!(vim.prompt().as_deref(), Some("/"));
    vim.keys("two<Enter>");
    assert_eq!(vim.cursor(), (1, 0));
    assert_eq!(vim.keys.show_mode(), None, "no recording");
    vim.keys(":/;");
    assert_eq!(vim.prompt().as_deref(), Some(":/;"));
}

#[test]
fn the_match_of_a_search_is_marked_until_noh() {
    let mut editor = Editor::new("alpha\nbeta\ngamma beta\n", false);
    assert_eq!(editor.keys("/beta<Enter>"), [Effect::Highlight(Some(((1, 0), (1, 4))))]);
    assert_eq!(editor.keys("n"), [Effect::Highlight(Some(((2, 6), (2, 10))))]);
    assert_eq!(editor.keys(":noh<Enter>"), [Effect::Highlight(None)]);
    assert_eq!(editor.keys(":nohlsearch<Enter>"), [Effect::Highlight(None)]);
}

#[test]
fn u_takes_back_what_undoes_a_line_and_u_after_it_takes_that_back() {
    let mut editor = Editor::new("one two", false);
    editor.keys("xxU");
    assert_eq!(editor.text, "one two");
    editor.keys("u");
    assert_eq!(editor.text, "e two", "u takes U back");
    let mut twice = Editor::new("one two", false);
    twice.keys("xxUU");
    assert_eq!(twice.text, "e two");
}

#[test]
fn a_yanked_line_pastes_after_a_visual_delete_and_undo_with_the_clipboard_shared_or_not() {
    for shared in [false, true] {
        let mut editor = Editor::new("one two\nthree\n", shared);
        editor.copy("older");
        editor.keys("vlldu");
        assert_eq!(editor.text, "one two\nthree\n");
        editor.keys("yyp");
        assert_eq!(editor.text, "one two\none two\nthree\n", "shared {shared}");
    }
}

#[test]
fn clipboard_text_with_a_last_line_break_pastes_as_whole_lines() {
    for (keys, shared) in [("\"+p", false), ("\"*p", false), ("p", true)] {
        let mut editor = Editor::new("one\ntwo", shared);
        editor.copy("x\n");
        editor.keys(keys);
        assert_eq!(editor.text, "one\nx\ntwo", "{keys}");
        let mut chars = Editor::new("one\ntwo", shared);
        chars.copy("x");
        chars.keys(keys);
        assert_eq!(chars.text, "oxne\ntwo", "{keys}");
    }
}

#[test]
fn the_star_register_is_the_clipboard() {
    let mut editor = Editor::new("one\ntwo\nthree", false);
    assert_eq!(editor.keys("\"*yy"), [Effect::Copy("one\n".into())]);
    editor.keys("j\"*p");
    assert_eq!(editor.text, "one\ntwo\none\nthree");
    assert_eq!(editor.clipboard, "one\n");
}

#[test]
fn insert_in_a_visual_block_types_in_every_line_and_esc_leaves_one_cursor() {
    let mut vim = Vim::new("abc\ndef\nghi\n");
    vim.keys("<C-V>jI");
    assert_eq!((vim.mode(), vim.carets()), (Mode::Insert, 2));
    vim.keys("X<Esc>");
    assert_eq!(
        (vim.text().as_str(), vim.mode(), vim.carets()),
        ("Xabc\nXdef\nghi\n", Mode::Normal, 1)
    );
}

#[test]
fn gv_selects_lines_and_blocks_again_in_their_mode() {
    let mut vim = Vim::new("abc\ndef\n");
    vim.keys("Vj<Esc>gv");
    assert_eq!(
        (vim.mode(), vim.selection()),
        (Mode::VisualLine, Some(((0, 0), (1, 0))))
    );
    let mut block = Vim::new("abc\ndef\n");
    block.keys("<C-V>jl<Esc>gv");
    assert_eq!(
        (block.mode(), block.selection()),
        (Mode::VisualBlock, Some(((0, 0), (1, 1))))
    );
}

#[test]
fn equals_hands_the_lines_it_reaches_to_the_editor() {
    let mut vim = Vim::new("  a\nb\n");
    vim.set_cursor(1, 0);
    assert_eq!(vim.keys("==").effects, [Effect::Reindent(1..2)]);
    let mut whole = Vim::new("a {\nb\n    }\n");
    assert_eq!(whole.keys("gg=G").effects, [Effect::Reindent(0..3)]);
    let mut motion = Vim::new("a\nb\nc\n");
    assert_eq!(motion.keys("=j").effects, [Effect::Reindent(0..2)]);
    assert_eq!(motion.keys("Vj=").effects, [Effect::Reindent(0..2)]);
    assert_eq!(motion.mode(), Mode::Normal);
}

#[test]
fn a_selection_moves_with_lines_the_editor_moved_and_keeps_its_shape() {
    let mut vim = Vim::new("a\nbb\ncc\nd");
    vim.set_cursor(1, 1);
    vim.keys("Vj");
    vim.resync("bb\ncc\na\nd");
    vim.set_selection((0, 1), (1, 1));
    assert_eq!((vim.mode(), vim.cursor()), (Mode::VisualLine, (1, 1)));
    assert_eq!(vim.selection(), Some(((0, 1), (1, 1))));
    vim.keys("d");
    assert_eq!(vim.text(), "a\nd", "whole lines go, as they were selected");
    vim.set_selection((0, 0), (1, 9));
    assert_eq!(
        (vim.mode(), vim.cursor()),
        (Mode::Normal, (1, 1)),
        "Normal mode selects nothing"
    );
}

#[test]
fn replacing_the_lines_keeps_the_selection_on_the_lines_it_was_on() {
    let mut vim = Vim::new("a\nb\nc\nd");
    vim.set_cursor(2, 0);
    vim.keys("vj");
    vim.replace_lines("b\nc\nd\ne\nf", 1);
    assert_eq!(vim.mode(), Mode::Visual);
    assert_eq!(vim.selection(), Some(((1, 0), (2, 0))));
    vim.keys("j");
    assert_eq!(vim.selection(), Some(((1, 0), (3, 0))));
}

#[test]
fn a_substitution_works_on_each_line_without_its_break() {
    let after = |text: &str, keys: &str| {
        let mut vim = Vim::new(text);
        vim.keys(keys);
        vim.text()
    };
    assert_eq!(after("a  \nb\nc\n", r":%s/\s+$//<Enter>"), "a\nb\nc\n");
    assert_eq!(after("a\nb\n", ":%s/$/;/<Enter>"), "a;\nb;\n");
    assert_eq!(after("foo\nbar\n", ":%s/foo$/x/<Enter>"), "x\nbar\n");
    assert_eq!(after("ab\nc", ":%s/[^x]*/-/<Enter>"), "-\n-");
    assert_eq!(
        after("a,\nb\n", r":%s/,\n/;/<Enter>"),
        "a;b\n",
        "a pattern that names the break takes it"
    );
}

#[test]
fn a_search_anchors_at_every_line() {
    let mut vim = Vim::new("x\nfn a\n");
    vim.keys("/^fn<Enter>");
    assert_eq!(vim.cursor(), (1, 0));
    let mut end = Vim::new("ab c\nab\n");
    end.keys("/ab$<Enter>");
    assert_eq!(end.cursor(), (1, 0));
    let mut none = Vim::new("a\nb\n");
    let effects = none.keys("/^$<Enter>").effects;
    assert!(
        matches!(effects.as_slice(), [Effect::Note(Note::PatternNotFound(_))]),
        "no empty line follows the last break: {effects:?}"
    );
}

#[test]
fn the_match_stands_for_an_ampersand_before_letters_too() {
    let mut vim = Vim::new("foo\n");
    vim.keys(":%s/foo/&bar/<Enter>");
    assert_eq!(vim.text(), "foobar\n");
}

#[test]
fn an_escaped_separator_is_part_of_the_text() {
    let mut vim = Vim::new("a\n");
    vim.keys(r":s/a/b\/c/<Enter>");
    assert_eq!(vim.text(), "b/c\n");
    vim.keys(r":s/b\/c/d/<Enter>");
    assert_eq!(vim.text(), "d\n");
    let mut bar = Vim::new("a|b\n");
    bar.keys(r":s|a\|b|x\|y|<Enter>");
    assert_eq!(bar.text(), "x|y\n");
}

#[test]
fn a_less_than_sign_reaches_the_prompt() {
    let mut vim = Vim::new("a<b\n");
    for c in ":s/</x/".chars() {
        vim.char(c);
    }
    assert_eq!(vim.prompt().as_deref(), Some(":s/</x/"));
    vim.keys("<Enter>");
    assert_eq!(vim.text(), "axb\n");
}

#[test]
fn an_indent_reaches_every_line_of_a_text_object() {
    let reached = |text: &str, at: (usize, usize), keys: &str| {
        let mut vim = Vim::new(text);
        vim.set_cursor(at.0, at.1);
        let effects = vim.keys(keys).effects;
        assert_eq!((vim.mode(), vim.selection()), (Mode::Normal, None), "{keys}");
        effects
    };
    let paragraphs = "a\nb\nc\n\nd\n";
    assert_eq!(reached(paragraphs, (1, 0), ">ip"), [Effect::Indent(0..3, 1)]);
    assert_eq!(reached(paragraphs, (1, 0), "=ip"), [Effect::Reindent(0..3)]);
    assert_eq!(reached(paragraphs, (1, 0), "<3ip"), [Effect::Indent(0..5, -1)]);
    assert_eq!(reached(paragraphs, (1, 0), ">ap"), [Effect::Indent(0..4, 1)]);
    assert_eq!(
        reached(paragraphs, (4, 0), ">ap"),
        [Effect::Indent(3..5, 1)],
        "the last paragraph takes the blank lines before it"
    );
    assert_eq!(reached(paragraphs, (3, 0), "=ap"), [Effect::Reindent(3..5)]);
    let three = "a\n\nb\n\nc\n";
    assert_eq!(reached(three, (0, 0), ">2ap"), [Effect::Indent(0..4, 1)]);
    assert_eq!(reached("a\n\n\n", (1, 0), ">ap"), [], "no paragraph follows");
    let block = "f {\n  a\n  b\n}\n";
    assert_eq!(reached(block, (1, 2), ">i{"), [Effect::Indent(1..3, 1)]);
    assert_eq!(reached(block, (1, 2), ">a{"), [Effect::Indent(0..4, 1)]);
    assert_eq!(reached("f(a,\n  b)\n", (1, 2), ">i("), [Effect::Indent(0..2, 1)]);
    assert_eq!(reached("one two\n", (0, 0), ">iw"), [Effect::Indent(0..1, 1)]);
    assert_eq!(
        reached("one\ntwo\n", (0, 0), ">i{"),
        [],
        "no brackets around the cursor"
    );
}

#[test]
fn toggling_case_moves_on_over_other_characters_and_when_repeated() {
    let after = |text: &str, keys: &str| {
        let mut vim = Vim::new(text);
        vim.keys(keys);
        (vim.text(), vim.cursor())
    };
    assert_eq!(after("a_b\n", "~~~"), ("A_B\n".into(), (0, 2)));
    assert_eq!(after("abc\n", "~.."), ("ABC\n".into(), (0, 2)));
    assert_eq!(after("a_b c\n", "3~"), ("A_B c\n".into(), (0, 3)));
    assert_eq!(
        after("a~b\n", "f~"),
        ("a~b\n".into(), (0, 1)),
        "only `~` itself moves on"
    );
}

#[test]
fn an_empty_pattern_of_a_substitution_is_the_last_one_searched_for() {
    let mut vim = Vim::new("foo bar\nfoo\n");
    vim.keys("/foo<Enter>");
    vim.keys(":%s//x/g<Enter>");
    assert_eq!(vim.text(), "x bar\nx\n");
    let mut fresh = Vim::new("ab\n");
    let effects = fresh.keys(":%s//x/g<Enter>").effects;
    assert_eq!(fresh.text(), "ab\n");
    assert!(
        matches!(effects.as_slice(), [Effect::Note(Note::NoPreviousPattern)]),
        "{effects:?}"
    );
}

#[test]
fn a_substitution_with_an_unknown_flag_changes_nothing_and_says_so() {
    let mut vim = Vim::new("a a\n");
    let effects = vim.keys(":%s/a/b/gc<Enter>").effects;
    assert_eq!(vim.text(), "a a\n");
    assert!(
        matches!(effects.as_slice(), [Effect::Note(Note::UnsupportedCommand(_))]),
        "{effects:?}"
    );
}

#[test]
fn an_empty_pattern_after_a_substitution_is_the_one_it_replaced() {
    let mut vim = Vim::new("foo bar foo\n");
    vim.keys("/bar<Enter>");
    vim.keys(":s/foo/x/<Enter>");
    vim.keys(":s//y/<Enter>");
    assert_eq!(vim.text(), "x bar y\n");
}
