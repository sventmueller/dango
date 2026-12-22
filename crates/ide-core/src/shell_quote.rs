//! Text as one word of a shell command line. `quote` is for `/bin/sh` and the shells that read single quotes as it
//! does; `quote_any_shell` also holds in fish, which reads `\\` and `\'` inside single quotes as escapes.

/// `text` in single quotes for `/bin/sh`, bash and zsh.
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// `text` as one word for sh, bash, zsh and fish: as it is when it holds only characters none of them treats
/// specially, else in single quotes, a single quote or backslash within in double quotes of their own, which fish
/// reads as the others do.
pub fn quote_any_shell(text: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"_@+:,./-".contains(&b);
    if !text.is_empty() && text.bytes().all(plain) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 2);
    out.push('\'');
    for c in text.chars() {
        match c {
            '\'' => out.push_str("'\"'\"'"),
            '\\' => out.push_str("'\"\\\\\"'"),
            c => out.push(c),
        }
    }
    out.push('\'');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_quoting_wraps_everything_and_closes_around_a_single_quote() {
        assert_eq!(quote(""), "''");
        assert_eq!(quote("cargo"), "'cargo'");
        assert_eq!(quote("it's"), r"'it'\''s'");
        assert_eq!(quote("''"), r"''\'''\'''");
        assert_eq!(quote("a\nb"), "'a\nb'");
        assert_eq!(quote("$HOME `id` \"x\""), "'$HOME `id` \"x\"'");
        assert_eq!(quote(r"a\b\"), r"'a\b\'");
        assert_eq!(quote("grüße 東京"), "'grüße 東京'");
    }

    #[test]
    fn a_safe_word_stays_bare_for_any_shell_and_anything_else_is_quoted() {
        assert_eq!(quote_any_shell("cargo"), "cargo");
        assert_eq!(quote_any_shell("a@b:c,d/e.f+g-h_i"), "a@b:c,d/e.f+g-h_i");
        assert_eq!(quote_any_shell(""), "''");
        assert_eq!(quote_any_shell("a b"), "'a b'");
        assert_eq!(quote_any_shell("=x"), "'=x'");
        assert_eq!(quote_any_shell("~/x"), "'~/x'");
        assert_eq!(quote_any_shell("a\nb"), "'a\nb'");
        assert_eq!(quote_any_shell("$HOME"), "'$HOME'");
        assert_eq!(quote_any_shell("grüße"), "'grüße'");
    }

    #[test]
    fn a_single_quote_or_backslash_for_any_shell_leaves_the_single_quotes_fish_would_read_as_escapes() {
        assert_eq!(quote_any_shell("it's"), r#"'it'"'"'s'"#);
        assert_eq!(quote_any_shell(r"a\b"), r#"'a'"\\"'b'"#);
        assert_eq!(quote_any_shell(r"end\"), r#"'end'"\\"''"#);
        assert_eq!(quote_any_shell(r"\'"), r#"''"\\"''"'"''"#);
    }
}
