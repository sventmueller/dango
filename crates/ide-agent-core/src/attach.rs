//! What a user message's attachments become in a prompt that has no place of its own for them: files and
//! selections as fenced text, pictures in base64.

use std::io::Read;
use std::path::Path;

use base64::Engine;

/// The largest file embedded whole; a bigger one is named by its path for the agent to read itself.
pub const MAX_EMBEDDED: u64 = 512 * 1024;

/// `data` in standard base64 with padding.
pub fn base64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

/// `data` of the type `media_type` as a `data:` URI.
pub fn data_uri(media_type: &str, data: &[u8]) -> String {
    format!("data:{media_type};base64,{}", base64(data))
}

/// Lines `first..=last` of `content`, counted from 1.
pub fn lines_of(content: &str, (first, last): (u32, u32)) -> String {
    content
        .lines()
        .skip(first.saturating_sub(1) as usize)
        .take(last.saturating_sub(first) as usize + 1)
        .collect::<Vec<_>>()
        .join("\n")
}

/// `content` in a code fence under `name`, with a longer fence when it holds one itself.
pub fn fenced(name: &str, content: &str) -> String {
    let fence = if content.contains("```") { "````" } else { "```" };
    format!("{name}\n{fence}\n{content}\n{fence}")
}

/// The text of the regular file at `path` if it is no larger than `MAX_EMBEDDED`; a pipe or device is never opened,
/// as reading one may not end.
pub fn small_text(path: &Path) -> Option<String> {
    if !std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_EMBEDDED) {
        return None;
    }
    let mut text = String::new();
    std::fs::File::open(path)
        .ok()?
        .take(MAX_EMBEDDED + 1)
        .read_to_string(&mut text)
        .ok()?;
    u64::try_from(text.len())
        .is_ok_and(|n| n <= MAX_EMBEDDED)
        .then_some(text)
}

/// The file at `full`, shown as `shown`, or its lines `lines`, as fenced text; one too large or not regular is
/// named as `named` instead.
pub fn file(shown: &Path, full: &Path, named: &Path, lines: Option<(u32, u32)>) -> String {
    match (small_text(full), lines) {
        (Some(content), Some(range)) => fenced(
            &format!("{}:{}-{}", shown.display(), range.0, range.1),
            &lines_of(&content, range),
        ),
        (Some(content), None) => fenced(&shown.display().to_string(), &content),
        (None, Some((first, last))) => format!("See lines {first}-{last} of {}.", named.display()),
        (None, None) => format!("See {}.", named.display()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard_alphabet_and_padding() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(base64(&[0xff, 0xfe, 0x00]), "//4A");
        assert_eq!(data_uri("image/png", b"abc"), "data:image/png;base64,YWJj");
    }

    #[test]
    fn a_file_shows_whole_or_its_lines_and_a_fence_inside_gets_a_longer_one() {
        let dir = ide_core::testing::scratch("attach-file");
        std::fs::write(dir.join("a.rs"), "one\ntwo\nthree\n").unwrap();
        let full = dir.join("a.rs");
        assert_eq!(
            file(Path::new("a.rs"), &full, &full, Some((2, 3))),
            "a.rs:2-3\n```\ntwo\nthree\n```"
        );
        assert_eq!(
            file(Path::new("a.rs"), &full, &full, None),
            "a.rs\n```\none\ntwo\nthree\n\n```"
        );
        let missing = dir.join("missing.rs");
        assert_eq!(
            file(Path::new("m"), &missing, &missing, Some((1, 2))),
            format!("See lines 1-2 of {}.", missing.display())
        );
        assert_eq!(fenced("x", "```"), "x\n````\n```\n````");
    }

    #[test]
    fn only_a_regular_file_is_embedded() {
        assert_eq!(
            file(Path::new("null"), Path::new("/dev/null"), Path::new("/dev/null"), None),
            "See /dev/null."
        );
        let dir = ide_core::testing::scratch("attach-regular");
        assert_eq!(small_text(&dir), None);
        let big = dir.join("big.txt");
        std::fs::write(&big, "x".repeat(usize::try_from(MAX_EMBEDDED).unwrap() + 1)).unwrap();
        assert_eq!(small_text(&big), None);
    }
}
