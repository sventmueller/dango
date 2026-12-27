//! Taking the app's entry out of OpenCode's configuration file, for which OpenCode has no command. All else in the file
//! stays as it is, comments included.

use std::path::{Path, PathBuf};

use ide_core::atomic_write;
use serde_json::Value;

use crate::SERVER;

/// The file of the list `opencode debug config` prints that has the entry which counts.
pub fn holder(sources: &Value) -> Option<PathBuf> {
    let source = (sources.as_array()?.iter().rev()).find(|source| entry(&source["info"]).is_some())?;
    source["path"].as_str().map(PathBuf::from)
}

/// The app's entry in a configuration.
pub(crate) fn entry(config: &Value) -> Option<&Value> {
    let servers = config.get("mcp")?;
    let nested = servers.get("servers").and_then(|all| all.get(SERVER));
    nested.or_else(|| servers.get(SERVER))
}

/// How often a file that changes meanwhile is read anew.
const TRIES: u32 = 3;

/// Takes the entry that starts `program` out of `file`; an error where the file holds none, cannot be read or keeps
/// changing.
pub fn take_out(file: &Path, program: &Path) -> std::io::Result<()> {
    take_out_of(file, program, || std::fs::read_to_string(file))
}

fn take_out_of(file: &Path, program: &Path, mut read: impl FnMut() -> std::io::Result<String>) -> std::io::Result<()> {
    let failed = |kind| std::io::Error::new(kind, file.display().to_string());
    let mut text = read()?;
    for _ in 0..TRIES {
        let left = without(&text, program)?.ok_or_else(|| failed(std::io::ErrorKind::InvalidData))?;
        let now = read()?;
        if now == text {
            return atomic_write::write_chosen(file, left.as_bytes());
        }
        text = now;
    }
    Err(failed(std::io::ErrorKind::ResourceBusy))
}

/// `text` without the entry that starts `program`; `None` where it has none or anything else would change with it.
fn without(text: &str, program: &Path) -> serde_json::Result<Option<String>> {
    let tokens = tokens(text);
    let Some((left, expected)) = cut(text, &tokens, parsed(text, &tokens)?, program) else {
        return Ok(None);
    };
    Ok((parsed(&left, &self::tokens(&left))? == expected).then_some(left))
}

/// `text` with the entry cut out, and what it has to say then.
fn cut(text: &str, tokens: &[Token], mut expected: Value, program: &Path) -> Option<(String, Value)> {
    let command = entry(&expected)?.pointer("/command/0")?.as_str()?;
    if Path::new(command) != program {
        return None;
    }
    let nested = expected
        .pointer("/mcp/servers")
        .is_some_and(|all| all.get(SERVER).is_some());
    let path: &[&str] = if nested {
        &["mcp", "servers", SERVER]
    } else {
        &["mcp", SERVER]
    };
    let parent = path[..path.len() - 1]
        .iter()
        .map(|key| format!("/{key}"))
        .collect::<String>();
    expected.pointer_mut(&parent)?.as_object_mut()?.remove(SERVER)?;

    let (mut key, mut end) = (0, 0);
    let mut object = 0;
    for name in path {
        (key, end) = member(text, tokens, object, name)?;
        object = key + 2;
    }
    let is_comma = |token: &&Token| text[(*token).clone()] == *",";
    let next = tokens.get(end).filter(is_comma);
    let (from, to) = match (next, tokens.get(key - 1).filter(is_comma)) {
        (Some(next), _) => {
            let after = &text[next.end..];
            let blank = after.len() - after.trim_start().len();
            (tokens[key].start, next.end + blank)
        }
        (_, Some(before)) => (before.start, tokens[end - 1].end),
        _ => (tokens[key].start, tokens[end - 1].end),
    };
    Some((format!("{}{}", &text[..from], &text[to..]), expected))
}

type Token = std::ops::Range<usize>;

/// The places of the strings, words and signs of JSON with comments.
fn tokens(text: &str) -> Vec<Token> {
    let bytes = text.as_bytes();
    let mut tokens = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let rest = &text[at..];
        let start = at;
        at += match bytes[at] {
            b'/' if rest.starts_with("//") => {
                at += rest.find('\n').unwrap_or(rest.len());
                continue;
            }
            b'/' if rest.starts_with("/*") => {
                at += rest.find("*/").map_or(rest.len(), |end| end + 2);
                continue;
            }
            byte if byte.is_ascii_whitespace() => {
                at += 1;
                continue;
            }
            b'"' => string_length(rest),
            b'{' | b'}' | b'[' | b']' | b':' | b',' => 1,
            _ => (rest.find(|c: char| c.is_whitespace() || "{}[]:,\"/".contains(c)))
                .filter(|length| *length > 0)
                .unwrap_or(rest.chars().next().map_or(1, char::len_utf8)),
        };
        tokens.push(start..at);
    }
    tokens
}

/// The length of the string `text` starts with, its quotes included.
fn string_length(text: &str) -> usize {
    let mut escaped = false;
    for (at, byte) in text.bytes().enumerate().skip(1) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' => escaped = true,
            b'"' => return at + 1,
            _ => {}
        }
    }
    text.len()
}

/// What the `tokens` of `text` say, without comments and commas before a closing bracket.
fn parsed(text: &str, tokens: &[Token]) -> serde_json::Result<Value> {
    let mut plain = String::with_capacity(text.len());
    for (at, token) in tokens.iter().enumerate() {
        let closes = (tokens.get(at + 1)).is_some_and(|next| matches!(&text[next.clone()], "}" | "]"));
        if !(closes && text[token.clone()] == *",") {
            plain.push_str(&text[token.clone()]);
            plain.push(' ');
        }
    }
    serde_json::from_str(&plain)
}

/// The key `name` of the object whose bracket is the token `object`, and the token after its value.
fn member(text: &str, tokens: &[Token], object: usize, name: &str) -> Option<(usize, usize)> {
    let quoted = format!("\"{name}\"");
    let mut key = object + 1;
    while let Some(token) = tokens.get(key) {
        let end = value_end(text, tokens, key + 2)?;
        if text[token.clone()] == quoted {
            return Some((key, end));
        }
        key = end + 1;
    }
    None
}

/// The token after the value that starts at the token `at`.
fn value_end(text: &str, tokens: &[Token], at: usize) -> Option<usize> {
    let mut depth = 0_usize;
    for (offset, token) in tokens.get(at..)?.iter().enumerate() {
        match &text[token.clone()] {
            "{" | "[" => depth += 1,
            "}" | "]" => depth = depth.checked_sub(1)?,
            _ => {}
        }
        if depth == 0 {
            return Some(at + offset + 1);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROGRAM: &str = "/Data Folder/ide-mcp";

    fn left(text: &str) -> Option<String> {
        without(&text.replace("NAME", SERVER), Path::new(PROGRAM))
            .ok()
            .flatten()
    }

    #[test]
    fn only_the_apps_entry_goes() {
        let ours = format!(r#""NAME": {{"type": "local", "command": ["{PROGRAM}", "--client", "opencode"]}}"#);
        for (text, expected) in [
            (
                format!(
                    "{{\n  // mine, {{ \"NAME\"\n  \"theme\": \"a\\\"//b\",\n  \"mcp\": {{\"servers\": {{{ours}}}}},\n}}\n"
                ),
                Some("{\n  // mine, { \"NAME\"\n  \"theme\": \"a\\\"//b\",\n  \"mcp\": {\"servers\": {}},\n}\n"),
            ),
            (
                format!("{{\"mcp\": {{\"servers\": {{\"a\": {{\"command\": [\"x\"]}}, {ours}}}}}}}"),
                Some("{\"mcp\": {\"servers\": {\"a\": {\"command\": [\"x\"]}}}}"),
            ),
            (
                format!("{{\"mcp\": {{{ours}, /* keep */ \"b\": {{}}}}}}"),
                Some("{\"mcp\": {/* keep */ \"b\": {}}}"),
            ),
            (
                "{\"mcp\": {\"NAME\": {\"command\": [\"/opt/other\"]}}}".to_owned(),
                None,
            ),
            ("{\"mcp\": {}}".to_owned(), None),
            (format!("{{\"mcp\": {{{ours}"), None),
            ("[1]".to_owned(), None),
        ] {
            assert_eq!(left(&text), expected.map(|text| text.replace("NAME", SERVER)), "{text}");
        }
    }

    #[test]
    fn what_changed_in_the_file_meanwhile_stays() {
        let folder = ide_core::testing::scratch("mcp-opencode-file");
        let file = folder.join("opencode.json");
        let with =
            |theme: &str| format!(r#"{{"theme": "{theme}", "mcp": {{"{SERVER}": {{"command": ["{PROGRAM}"]}}}}}}"#);
        let mut reads = vec![with("new"), with("new"), with("old")];
        take_out_of(&file, Path::new(PROGRAM), || Ok(reads.pop().unwrap())).unwrap();
        assert_eq!(
            std::fs::read_to_string(&file).unwrap(),
            r#"{"theme": "new", "mcp": {}}"#
        );
        let mut count = 0;
        let always = || {
            count += 1;
            Ok(with(&count.to_string()))
        };
        let gave_up = take_out_of(&file, Path::new(PROGRAM), always).unwrap_err();
        assert_eq!(gave_up.kind(), std::io::ErrorKind::ResourceBusy);
    }

    #[test]
    fn the_file_that_counts_is_the_last_with_the_entry() {
        let info = |name: &str| serde_json::json!({"mcp": {"servers": {(name): {"command": ["x"]}}}});
        let sources = serde_json::json!([
            {"type": "document", "path": "/a", "info": info(SERVER)},
            {"type": "document", "path": "/b", "info": info(SERVER)},
            {"type": "document", "path": "/c", "info": info("other")},
        ]);
        assert_eq!(holder(&sources), Some("/b".into()));
        assert_eq!(holder(&serde_json::json!([])), None);
    }
}
