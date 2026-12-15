use super::*;
use crate::syntax::{Language, Syntax};
use crate::text::Text;
use crate::{Document, Edit};

/// A small random generator, so that the tests need no crate and give the same inputs every run.
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from(self.0 % u64::try_from(n.max(1)).unwrap()).unwrap()
    }

    fn pick<'a>(&mut self, items: &[&'a str]) -> &'a str {
        items[self.below(items.len())]
    }
}

const PIECES: [&str; 16] = [
    "(", ")", "[", "]", "{", "}", "\n", "\n", "a", " ", "\"", "\"(\"", "/*", "*/", "// {", "x = ",
];

fn rust() -> Language {
    Language::named("rust").unwrap()
}

fn lexed(text: &str) -> Document {
    let mut document = Document::untitled(text);
    document.set_language(Some(rust()));
    document.highlight(0..usize::MAX);
    document
}

/// The depths a walk through every bracket of `text`, lexed anew, gives, with one stack per kind of bracket.
fn walked(text: &str) -> Vec<Vec<BracketDepth>> {
    let text = Text::new(text);
    let mut syntax = Syntax::new(Some(rust()), text.line_count());
    syntax.highlight(&text, 0..usize::MAX, None);
    let lines = &syntax.lines;
    let mut depths: Vec<Vec<BracketDepth>> = Vec::new();
    let mut stacks: [Vec<(usize, usize)>; KINDS] = Default::default();
    for (n, line) in lines.iter().enumerate() {
        let mut row = Vec::new();
        for bracket in line.as_ref().unwrap().brackets.iter() {
            let (kind, opening) = kind_of(bracket.ch).unwrap();
            let open: usize = stacks.iter().map(Vec::len).sum();
            let (depth, partner) = if opening {
                stacks[kind].push((n, row.len()));
                (open + 1, Partner::Missing)
            } else if let Some((line, index)) = stacks[kind].pop() {
                let partner: &mut Vec<BracketDepth> = if line == n { &mut row } else { &mut depths[line] };
                partner[index].partner = Partner::Found;
                (open, Partner::Found)
            } else {
                (0, Partner::Missing)
            };
            row.push(BracketDepth {
                column: bracket.utf16,
                depth: u32::try_from(depth).unwrap(),
                partner,
            });
        }
        depths.push(row);
    }
    depths
}

#[test]
fn depths_count_brackets_of_every_kind_and_skip_strings_and_comments() {
    let document = lexed("fn a() {\n    b[\"(\"]; // {\n    c({ d })\n}\n");
    let found = |column, depth| BracketDepth {
        column,
        depth,
        partner: Partner::Found,
    };
    assert_eq!(
        document.bracket_depths(0..10),
        [
            vec![found(4, 1), found(5, 1), found(7, 1)],
            vec![found(5, 2), found(9, 2)],
            vec![found(5, 2), found(6, 3), found(10, 3), found(11, 2)],
            vec![found(0, 1)],
            vec![],
        ]
    );
}

#[test]
fn a_bracket_turns_missing_only_once_every_line_it_depends_on_is_lexed() {
    let mut text = String::from(")\n{\n");
    text.push_str(&"a\n".repeat(10_000));
    let mut document = Document::untitled(&text);
    document.set_language(Some(rust()));
    document.highlight(0..2);
    let partners = |document: &Document| -> Vec<Partner> {
        document
            .bracket_depths(0..2)
            .iter()
            .flatten()
            .map(|b| b.partner)
            .collect()
    };
    assert_eq!(
        partners(&document),
        [Partner::Missing, Partner::Unknown],
        "the opening one may still find its partner below"
    );
    document.highlight(0..usize::MAX);
    assert_eq!(partners(&document), [Partner::Missing, Partner::Missing]);
}

#[test]
fn a_line_too_long_to_lex_leaves_brackets_undecided() {
    let text = format!("{{\n{}\n", "a".repeat(crate::syntax::LONGEST_LEXED_LINE + 1));
    let document = lexed(&text);
    let depths = document.bracket_depths(0..1);
    assert_eq!(depths[0][0].partner, Partner::Unknown);
}

#[test]
fn random_edits_keep_the_depths_a_walk_through_the_whole_text_gives() {
    let mut rng = Rng(0x0b5a_c4e7_d3b7);
    for _ in 0..200 {
        let text: String = (0..rng.below(40)).map(|_| rng.pick(&PIECES)).collect();
        let mut document = lexed(&text);
        let mut shown = document.bracket_depths(0..usize::MAX);
        for _ in 0..8 {
            let len = document.text().len_utf16();
            let a = rng.below(len + 1);
            let b = (a + rng.below(6)).min(len);
            let inserted: String = (0..rng.below(3)).map(|_| rng.pick(&PIECES)).collect();
            let old_lines = document.text().line_count();
            let first = document.text().line_of(document.text().utf16_to_byte(a).unwrap());
            let old_last = document.text().line_of(document.text().utf16_to_byte(b).unwrap());
            if document
                .apply(Edit {
                    range_utf16: a..b,
                    text: inserted,
                })
                .is_err()
            {
                continue;
            }
            let visible = rng.below(document.text().line_count());
            let mut reported = Vec::new();
            reported.extend(document.highlight(visible..visible + 2));
            reported.extend(document.highlight(0..usize::MAX));
            let now = document.bracket_depths(0..usize::MAX);
            let context = document.text().to_string();
            assert_eq!(now, walked(&context), "{context:?}");
            let new_lines = document.text().line_count();
            let unreported = |n: usize| !reported.iter().any(|r| r.contains(&n));
            for (n, (now_line, shown_line)) in now.iter().zip(&shown).enumerate().take(first) {
                assert!(now_line == shown_line || !unreported(n), "line {n} of {context:?}");
            }
            for (old, shown_line) in shown.iter().enumerate().skip(old_last + 1) {
                let n = old + new_lines - old_lines;
                assert!(now[n] == *shown_line || !unreported(n), "line {n} of {context:?}");
            }
            shown = now;
        }
    }
}
