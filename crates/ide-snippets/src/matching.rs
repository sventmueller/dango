//! Which snippets fit what was typed, and how much of it one replaces. A prefix may hold characters that are no part of
//! a word, such as `for-each` or `!`, so it is compared with the text before the cursor rather than with its last word.

/// How well a prefix fits, the best first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rank {
    /// It was typed as it is.
    Exact,
    /// It starts with what was typed, in any case, or nothing was typed.
    Start,
    /// The letters typed appear in it in order.
    Letters,
}

/// How a prefix fits the text before the cursor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub rank: Rank,
    /// How much before the cursor was typed of it, in UTF-16 code units.
    pub typed: usize,
}

fn in_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

/// How `prefix` fits the end of `before`, the line up to the cursor or its last part; `None` if it does not.
pub fn matches(before: &str, prefix: &str) -> Option<Match> {
    let wanted: Vec<char> = prefix.chars().collect();
    let mut tail: Vec<char> = before.chars().rev().take(wanted.len() + 1).collect();
    tail.reverse();
    // The longest end of the text that begins the prefix, not from within a word.
    for start in tail.len().saturating_sub(wanted.len())..tail.len() {
        let typed = &tail[start..];
        let within_word = in_word(typed[0]) && start > 0 && in_word(tail[start - 1]);
        if !within_word && typed.iter().zip(&wanted).all(|(a, b)| same(*a, *b)) {
            return Some(Match {
                rank: if typed == wanted { Rank::Exact } else { Rank::Start },
                typed: typed.iter().map(|c| c.len_utf16()).sum(),
            });
        }
    }
    let word: Vec<char> = before.chars().rev().take_while(|c| in_word(*c)).collect();
    let mut letters = wanted.iter();
    word.iter().rev().all(|c| letters.any(|l| same(*l, *c))).then(|| Match {
        rank: if word.is_empty() { Rank::Start } else { Rank::Letters },
        typed: word.iter().map(|c| c.len_utf16()).sum(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fit(before: &str, prefix: &str) -> Option<(Rank, usize)> {
        matches(before, prefix).map(|m| (m.rank, m.typed))
    }

    #[test]
    fn what_was_typed_ranks_as_the_whole_prefix_its_start_or_its_letters() {
        assert_eq!(fit("    for", "for"), Some((Rank::Exact, 3)));
        assert_eq!(fit("x = Fo", "for"), Some((Rank::Start, 2)));
        assert_eq!(fit("fr", "for"), Some((Rank::Letters, 2)));
        assert_eq!(fit("fx", "for"), None);
        assert_eq!(fit("FOR", "for"), Some((Rank::Start, 3)));
        assert_eq!(fit("", "for"), Some((Rank::Start, 0)));
        assert_eq!(fit("a.", "for"), Some((Rank::Start, 0)));
    }

    #[test]
    fn a_prefix_does_not_begin_within_a_word() {
        assert_eq!(fit("transfor", "for"), None);
        assert_eq!(fit("before", "for"), None);
        assert_eq!(fit("x.for", "for"), Some((Rank::Exact, 3)));
    }

    #[test]
    fn a_prefix_with_other_characters_is_compared_whole() {
        assert_eq!(fit("  for-ea", "for-each"), Some((Rank::Start, 6)));
        assert_eq!(fit("<div>!", "!"), Some((Rank::Exact, 1)));
        assert_eq!(fit("a#in", "#include"), Some((Rank::Start, 3)));
        assert_eq!(fit("for each", "for each"), Some((Rank::Exact, 8)));
    }

    #[test]
    fn lengths_count_utf16_units() {
        assert_eq!(fit("😀", "😀!"), Some((Rank::Start, 2)));
        assert_eq!(fit("ÄN", "änd"), Some((Rank::Start, 2)));
    }
}
