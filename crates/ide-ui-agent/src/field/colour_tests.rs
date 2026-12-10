use super::*;
use splat_markdown::highlight::Token;

/// What the text storage gives text the user types, before it is coloured.
const TYPED: Style = Style {
    token: Some(Token::Html),
    bold: true,
    italic: true,
    strike: true,
};

/// A text storage as the colouring sees it: UTF-16 units, each with its look.
#[derive(Default)]
struct Storage {
    units: Vec<u16>,
    looks: Vec<Option<Style>>,
    colours: Colours,
}

impl Storage {
    fn text(&self) -> String {
        String::from_utf16(&self.units).expect("whole characters")
    }

    /// Replaces the characters `chars` of the text with `with`, as typing, pasting or deleting does.
    fn replace(&mut self, chars: Range<usize>, with: &str) {
        let text = self.text();
        let unit = |c: usize| text.chars().take(c).map(char::len_utf16).sum::<usize>();
        let r = unit(chars.start)..unit(chars.end);
        let new: Vec<u16> = with.encode_utf16().collect();
        self.units.splice(r.clone(), new.iter().copied());
        self.looks
            .splice(r.clone(), std::iter::repeat_n(Some(TYPED), new.len()));
        let delta = isize::try_from(new.len()).unwrap() - isize::try_from(r.len()).unwrap();
        self.colours.edited(NSRange::new(r.start, new.len()), delta);
    }

    fn insert(&mut self, at: usize, with: &str) {
        self.replace(at..at, with);
    }

    fn colour(&mut self) {
        let units = self.units.clone();
        let region = self.colours.follow(
            units.len(),
            |r| String::from_utf16(&units[r]).expect("whole characters"),
            || String::from_utf16(&units).expect("whole characters"),
        );
        if let (Some(region), Some(parsed)) = (region, &self.colours.parsed) {
            let (whole, styled) = in_units(parsed.doc.text(), &parsed.spans, &region);
            paint(&mut self.looks, whole, styled);
        }
    }

    /// Checks the looks against those of the whole text coloured at once.
    fn check(&self, step: &str) {
        let text = self.text();
        let parsed = parse_and_color(&text);
        let mut looks = vec![Some(TYPED); self.units.len()];
        let (whole, styled) = in_units(&text, &parsed.spans, &(Byte::new(0)..Byte::new(text.len())));
        paint(&mut looks, whole, styled);
        assert_eq!(self.looks, looks, "{step}: {text:?}");
    }
}

fn paint(looks: &mut [Option<Style>], whole: NSRange, styled: Vec<(NSRange, Style)>) {
    looks[whole.location..whole.location + whole.length].fill(None);
    for (at, look) in styled {
        looks[at.location..at.location + at.length].fill(Some(look));
    }
}

const TEXT: &str = "# Goal 🎯\n\nSome *new* text with `code` and [a link][r].\n\n- one\n- two\n\n```rust\nfn main() {}\n```\n\nÜbrig **fett** und _kursiv_\n";

#[test]
fn typing_character_by_character_colours_as_the_whole_text_coloured_at_once() {
    let mut storage = Storage::default();
    for (n, c) in TEXT.chars().enumerate() {
        storage.insert(n, &c.to_string());
        storage.colour();
        storage.check(&format!("after character {n}"));
    }
}

fn step(storage: &mut Storage, name: &str, chars: Range<usize>, with: &str) {
    storage.replace(chars, with);
    storage.colour();
    storage.check(name);
}

#[test]
fn edits_far_from_the_text_they_recolour_colour_as_the_whole_text() {
    let mut storage = Storage::default();
    storage.insert(0, TEXT);
    storage.colour();
    storage.check("all of it");
    step(&mut storage, "a fence opened above the rest", 0..0, "```\n");
    step(&mut storage, "the fence closed again", 0..4, "");
    let end = storage.text().chars().count();
    step(
        &mut storage,
        "a definition far below its reference",
        end..end,
        "\n[r]: https://example.com\n",
    );
    step(&mut storage, "text into a run of equal characters", 20..20, "*");
    step(&mut storage, "a heading made a paragraph", 0..2, "");
    step(&mut storage, "a line joined to the next", 6..8, " ");
    let end = storage.text().chars().count();
    step(&mut storage, "everything deleted", 0..end, "");
}

#[test]
fn several_edits_before_one_colouring_are_coloured_together() {
    let mut storage = Storage::default();
    storage.insert(0, TEXT);
    storage.colour();
    storage.insert(30, "**strong** ");
    storage.insert(2, "New ");
    storage.replace(50..55, "`x`");
    storage.colour();
    storage.check("three edits");
}

#[test]
fn nothing_is_coloured_again_without_an_edit_and_all_after_being_forgotten() {
    let mut storage = Storage::default();
    storage.insert(0, TEXT);
    storage.colour();
    let units = storage.units.clone();
    assert_eq!(storage.colours.follow(units.len(), |_| panic!(), || panic!()), None);
    storage.colours.forget();
    let whole = String::from_utf16(&units).unwrap();
    let region = storage.colours.follow(units.len(), |_| panic!(), || whole.clone());
    assert_eq!(region, Some(Byte::new(0)..Byte::new(whole.len())));
}

#[test]
fn merged_edits_cover_what_changed_between_the_texts() {
    let mut since = Since::Unchanged;
    // "abcdefghij": "cd" becomes "XYZ", then "h" of "abXYZefghij" goes, then "Q" goes in front.
    since.merge(&(2..4), 3);
    since.merge(&(8..9), 0);
    since.merge(&(0..0), 1);
    let Since::Edit { old, new_end } = since else {
        panic!("an edit");
    };
    let (before, after) = ("abcdefghij", "QabXYZefgij");
    assert_eq!(before[..old.start], after[..old.start]);
    assert_eq!(before[old.end..], after[new_end..]);
    let mut unknown = Since::Unknown;
    unknown.merge(&(0..1), 1);
    assert_eq!(unknown, Since::Unknown);
}

#[test]
fn headings_emphasis_code_and_list_markers_are_styled_and_plain_text_is_not() {
    let text = "# Goal\n\nSome *new* text with `code`.\n\n- one\n";
    let parsed = parse_and_color(text);
    let found: Vec<(&str, Style)> = parsed
        .spans
        .iter()
        .map(|(r, s)| (&text[r.start.get()..r.end.get()], *s))
        .collect();
    let has = |wanted: &dyn Fn(&str, &Style) -> bool| found.iter().any(|(s, l)| wanted(s, l));
    assert!(has(&|s, l| s.contains("Goal")
        && l.token == Some(Token::Heading)
        && l.bold));
    assert!(has(&|s, l| s == "new" && l.italic));
    assert!(has(&|s, l| s.contains("code") && l.token == Some(Token::Code)));
    assert!(has(&|s, l| s.starts_with('-') && l.token == Some(Token::ListMarker)));
    assert!(!has(&|s, _| s.contains("Some")), "plain text keeps its look");
}
