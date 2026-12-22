//! Reading the text of a file outside the project, off the main thread and no further than what goes along: the rest
//! of a large file or the lines around an excerpt are never held.

use std::io::{self, BufRead, BufReader, Read};
use std::path::Path;

use ide_core::small_file::{self, Links};

/// The start of the file at `path` as text, at most `limit` characters, and whether the file holds more; `None` when
/// it is no text or cannot be read.
pub(super) fn whole(path: &Path, limit: usize) -> Option<(String, bool)> {
    // A character takes up to four bytes, so this many hold `limit` characters even after a split last one.
    let most = u64::try_from(limit).ok()?.saturating_mul(4).saturating_add(3);
    let (mut bytes, mut more) = match small_file::read(path, most, Links::Follow) {
        Ok(bytes) => (bytes, false),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
            let (file, _) = small_file::open(path, Links::Follow).ok()?;
            let mut bytes = Vec::with_capacity(usize::try_from(most).ok()?.saturating_add(1));
            file.take(most.saturating_add(1)).read_to_end(&mut bytes).ok()?;
            let more = bytes.len() as u64 > most;
            bytes.truncate(usize::try_from(most).ok()?);
            (bytes, more)
        }
        Err(_) => return None,
    };
    let valid = match std::str::from_utf8(&bytes) {
        Ok(text) => text,
        Err(e) if more && e.error_len().is_none() => std::str::from_utf8(&bytes[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    let end = match valid.char_indices().nth(limit) {
        Some((end, _)) => {
            more = true;
            end
        }
        None => valid.len(),
    };
    bytes.truncate(end);
    Some((String::from_utf8(bytes).ok()?, more))
}

/// Lines `first` to `last` of the file at `path`, counted from 1 and joined by line feeds; `None` when they are no
/// text or the file cannot be read.
pub(super) fn lines(path: &Path, first: u32, last: u32) -> Option<String> {
    let (file, _) = small_file::open(path, Links::Follow).ok()?;
    let mut reader = BufReader::new(file);
    for _ in 1..first {
        if reader.skip_until(b'\n').ok()? == 0 {
            return Some(String::new());
        }
    }
    let mut text = Vec::new();
    for n in first..=last {
        if n > first {
            text.push(b'\n');
        }
        let start = text.len();
        if reader.read_until(b'\n', &mut text).ok()? == 0 {
            text.truncate(start.saturating_sub(usize::from(n > first)));
            break;
        }
        // As `str::lines` ends a line: at a line feed, with a carriage return before it.
        if text.ends_with(b"\n") {
            text.pop();
            if text.ends_with(b"\r") {
                text.pop();
            }
        }
    }
    String::from_utf8(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_large_text_is_read_only_as_far_as_its_limit_and_says_it_holds_more() {
        let dir = ide_core::testing::scratch("outside-read-whole");
        let small = dir.join("small.md");
        std::fs::write(&small, "äbc\n").unwrap();
        assert_eq!(whole(&small, 10), Some(("äbc\n".to_string(), false)));
        assert_eq!(
            whole(&small, 4),
            Some(("äbc\n".to_string(), false)),
            "exactly the limit is not cut"
        );
        assert_eq!(whole(&small, 2), Some(("äb".to_string(), true)));
        let large = dir.join("large.md");
        std::fs::write(&large, "ü".repeat(10_000)).unwrap();
        let (text, more) = whole(&large, 1000).unwrap();
        assert!(more);
        assert_eq!(
            text.chars().count(),
            1000,
            "a character split at the read limit is not lost"
        );
        let binary_tail = dir.join("tail.bin");
        let mut bytes = "a".repeat(100).into_bytes();
        bytes.extend([0xff; 100]);
        std::fs::write(&binary_tail, &bytes).unwrap();
        assert_eq!(
            whole(&binary_tail, 10),
            Some(("a".repeat(10), true)),
            "only what is read must be text"
        );
        let binary = dir.join("x.bin");
        std::fs::write(&binary, [0xff, 0xfe, 0x00]).unwrap();
        assert_eq!(whole(&binary, 10), None);
    }

    #[test]
    fn an_excerpt_reads_its_lines_as_str_lines_splits_them() {
        let dir = ide_core::testing::scratch("outside-read-lines");
        let path = dir.join("notes.md");
        std::fs::write(&path, "one\r\ntwo\n\nfour\nfive\r").unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        for (first, last) in [(1, 1), (1, 2), (2, 4), (3, 3), (4, 5), (5, 9), (7, 9), (1, u32::MAX)] {
            let skip = usize::try_from(first - 1).unwrap();
            let take = usize::try_from(last - first).unwrap().saturating_add(1);
            let expected: Vec<&str> = content.lines().skip(skip).take(take).collect();
            assert_eq!(
                lines(&path, first, last),
                Some(expected.join("\n")),
                "lines {first}-{last}"
            );
        }
    }

    #[test]
    fn an_excerpt_needs_no_text_beyond_its_lines() {
        let dir = ide_core::testing::scratch("outside-read-excerpt");
        let path = dir.join("log.txt");
        let mut bytes = b"first\nsecond\n".to_vec();
        bytes.extend([0xff; 64]);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(lines(&path, 1, 2), Some("first\nsecond".to_string()));
        assert_eq!(lines(&path, 2, 3), None, "the lines it takes must be text");
    }

    #[test]
    fn a_named_pipe_is_refused_without_waiting_for_a_writer() {
        let dir = ide_core::testing::scratch("outside-read-fifo");
        let path = dir.join("slow");
        ide_core::testing::named_pipe(&path);
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send((whole(&path, 10), lines(&path, 1, 2))));
        let read = receiver
            .recv_timeout(Duration::from_secs(10))
            .expect("the read waited for a writer");
        assert_eq!(read, (None, None));
    }
}
