//! What a user message's attachments become in a prompt that has no place of its own for them: files and
//! selections as fenced text, pictures in base64.

use std::io::{self, Read};
use std::path::{Path, PathBuf};

use base64::Engine;
use ide_thread::Attachment;

/// The largest file embedded whole; a bigger one is named by its path for the agent to read itself.
pub const MAX_EMBEDDED: u64 = 512 * 1024;

/// `data` in standard base64 with padding.
pub fn base64(data: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(data)
}

pub fn data_uri(media_type: &str, data: &[u8]) -> String {
    format!("data:{media_type};base64,{}", base64(data))
}

/// The base64 text of the `data:` URI `uri`; none where it holds its data in another way.
pub fn in_data_uri(uri: &str) -> Option<&str> {
    let (_, data) = uri.strip_prefix("data:")?.split_once(";base64,")?;
    Some(data)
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

/// `content` in a code fence under `name`, longer than any it holds itself.
pub fn fenced(name: &str, content: &str) -> String {
    let longest = content.split(|c| c != '`').map(str::len).max().unwrap_or(0);
    let fence = "`".repeat(longest.saturating_add(1).max(3));
    format!("{name}\n{fence}\n{content}\n{fence}")
}

/// The text of the regular file at `path` if it is no larger than `MAX_EMBEDDED`; a pipe or device is never opened,
/// as reading one may not end. A file that is not text gives none in silence, any other failure is reported.
pub fn small_text(path: &Path) -> Option<String> {
    let read = || -> io::Result<Option<String>> {
        let meta = std::fs::metadata(path)?;
        if !meta.is_file() || meta.len() > MAX_EMBEDDED {
            return Ok(None);
        }
        let mut text = String::new();
        let length = std::fs::File::open(path)?
            .take(MAX_EMBEDDED + 1)
            .read_to_string(&mut text)?;
        Ok((length as u64 <= MAX_EMBEDDED).then_some(text))
    };
    match read() {
        Err(error) if error.kind() == io::ErrorKind::InvalidData => None,
        read => ide_core::diag::unless_missing("reading a file attached to a prompt", path, read)?,
    }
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

/// Lines `lines` of the file at `path`, whose text `selected` the user picked.
pub fn selection(path: &Path, lines: (u32, u32), selected: &str) -> String {
    fenced(&format!("{}:{}-{}", path.display(), lines.0, lines.1), selected)
}

/// `attachment` as text, for a prompt that has no place of its own for it: a file, a selection in one, or what comes
/// from elsewhere; none for a picture. `cwd` is what a path is relative to and `named` how the agent knows one.
pub fn as_text(attachment: &Attachment, cwd: &Path, named: impl Fn(&Path) -> PathBuf) -> Option<String> {
    match attachment {
        Attachment::Image { .. } | Attachment::Unknown(_) => None,
        Attachment::File { path, lines } => {
            let full = cwd.join(path);
            Some(file(&named(path), &full, &named(&full), *lines))
        }
        Attachment::Selection { path, lines, text } => Some(selection(&named(path), *lines, text)),
        Attachment::External { source, text, .. } => Some(ide_thread::external_text(source, text)),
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
        assert_eq!(in_data_uri("data:image/png;base64,YWJj"), Some("YWJj"));
        assert_eq!(in_data_uri("data:text/plain,abc"), None);
        assert_eq!(in_data_uri("https://example.org/;base64,YWJj"), None);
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
    fn an_attachment_is_named_as_the_agent_knows_it_and_a_picture_has_no_text() {
        let there = |path: &Path| Path::new("/there").join(path);
        let selected = Attachment::Selection {
            path: "a.md".into(),
            lines: (2, 3),
            text: "```sh\nls\n```".into(),
        };
        assert_eq!(
            as_text(&selected, Path::new("/here"), there).as_deref(),
            Some("/there/a.md:2-3\n````\n```sh\nls\n```\n````")
        );
        let gone = Attachment::File {
            path: "gone.rs".into(),
            lines: None,
        };
        assert_eq!(
            as_text(&gone, Path::new("/no/such/folder"), there).as_deref(),
            Some("See /no/such/folder/gone.rs.")
        );
        let picture = Attachment::Image {
            name: None,
            media_type: "image/png".into(),
            data: vec![1].into(),
        };
        assert_eq!(as_text(&picture, Path::new("/here"), Path::to_path_buf), None);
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
        let binary = dir.join("binary");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(small_text(&binary), None);
        assert_eq!(small_text(&dir.join("gone")), None);
    }

    #[test]
    fn a_fence_is_longer_than_any_the_content_holds() {
        assert_eq!(fenced("x", "a"), "x\n```\na\n```");
        assert_eq!(fenced("x", "````\na\n````"), "x\n`````\n````\na\n````\n`````");
    }
}
