//! Comments that stand on their own (E515): the id of a decision follows in parentheses as a reference to
//! docs/plan.md, never as part of the sentence, so the reason reads without looking the id up.

use std::path::Path;

use crate::source::relative;

/// The folders whose Rust files the rule reads.
const FOLDERS: [&str; 3] = ["crates", "src", "xtask/src"];

/// The comments below `root`'s folders whose sentence needs a decision's id; or how many files it read.
pub(super) fn check(root: &Path) -> Result<String, Vec<String>> {
    let mut files = Vec::new();
    for folder in FOLDERS {
        super::origin::collect(&root.join(folder), &mut files).map_err(|why| vec![why])?;
    }
    files.retain(|file| file.extension().is_some_and(|extension| extension == "rs"));
    files.sort();
    let mut problems = Vec::new();
    for file in &files {
        let name = relative(root, file);
        match std::fs::read_to_string(file) {
            Ok(text) => problems.extend(leaning(&text).into_iter().map(|(line, id)| {
                format!(
                    "{name}:{line}: the comment only makes sense to who looks up {id}; say it in words and put the id \
                     in parentheses after them (E515)"
                )
            })),
            Err(error) => problems.push(format!("{name}: {error}")),
        }
    }
    if problems.is_empty() {
        Ok(format!("comments of {} files stand on their own", files.len()))
    } else {
        Err(problems)
    }
}

/// The comments of `text` that use a decision's id as a word of the sentence: the line each begins on and the id.
fn leaning(text: &str) -> Vec<(usize, String)> {
    let mut found = Vec::new();
    let mut block: Option<(usize, String)> = None;
    for (n, line) in text.lines().chain([""]).enumerate() {
        if let Some(comment) = line.trim_start().strip_prefix("//") {
            let (_, words) = block.get_or_insert_with(|| (n + 1, String::new()));
            words.push(' ');
            words.push_str(comment.trim_start_matches(['/', '!']));
        } else if let Some((start, words)) = block.take()
            && let Some(id) = bare_id(&words)
        {
            found.push((start, id));
        }
    }
    found
}

/// The first id of a decision in `words` outside parentheses and code.
fn bare_id(words: &str) -> Option<String> {
    let mut plain = String::new();
    let (mut depth, mut code) = (0usize, false);
    for c in words.chars() {
        match c {
            '`' => code = !code,
            '(' if !code => depth += 1,
            ')' if !code => depth = depth.saturating_sub(1),
            _ if depth == 0 && !code => plain.push(c),
            _ => {}
        }
    }
    plain
        .split(|c: char| !c.is_alphanumeric())
        .find(|word| {
            word.strip_prefix('E')
                .is_some_and(|n| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_id_may_follow_the_words_but_not_replace_them() {
        let text = "/// Never blocks (E197).\nfn a() {}\n// The bound of\n// E197.\nlet s = \"E1\";\n//! As `E12` prints\n\n\
                    // The error E0502 and a key (see docs/plan.md, E3)\n";
        assert_eq!(leaning(text), [(3, "E197".to_string())]);
    }

    #[test]
    fn a_leaning_comment_in_a_real_file_is_found() {
        let main = std::fs::read_to_string(crate::root().join("src/main.rs")).unwrap();
        assert_eq!(leaning(&main), []);
        assert_eq!(leaning(&format!("{main}\n// See E22.\n")).len(), 1);
    }
}
