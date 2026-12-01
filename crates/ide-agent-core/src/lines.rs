//! Reading an agent's output line by line, so that one bad line ends neither the session nor the lines after it.

use std::borrow::Cow;
use std::io::BufRead;

use ide_process::framing::{self, Line};

/// How much room for a line the reader keeps between lines; one frame with large pictures would otherwise keep its
/// size reserved for the session's life.
const LINE_KEPT: usize = 1024 * 1024;

/// Reads `reader` line by line to its end, handing each line to `each`: one not in UTF-8 with replacement characters,
/// one longer than `limit` not at all, each reported under `label`.
pub fn read_lines(reader: &mut impl BufRead, limit: usize, label: &str, mut each: impl FnMut(&str)) {
    let mut line = Vec::new();
    loop {
        if line.capacity() > LINE_KEPT {
            line = Vec::new();
        }
        match framing::read_line(reader, &mut line, limit) {
            Ok(Line::End) => break,
            Err(error) => {
                ide_core::diag::report(&format!("{label}: reading from the agent"), error);
                break;
            }
            Ok(Line::TooLong) => ide_core::diag::report(
                &format!("{label}: a line of the agent was skipped"),
                format_args!("it is longer than {limit} bytes"),
            ),
            Ok(Line::Read) => {
                let text = String::from_utf8_lossy(&line);
                if let Cow::Owned(_) = text {
                    ide_core::diag::report(
                        &format!("{label}: a line of the agent is not UTF-8"),
                        "read with replacement characters",
                    );
                }
                each(&text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_not_in_utf8_or_too_long_is_reported_and_the_lines_after_it_still_come() {
        let input: &[u8] = b"{\"a\":1}\n\xff\xfe{\"b\":2}\n0123456789abcdef\n{\"c\":3}\n";
        let mut lines = Vec::new();
        read_lines(&mut &input[..], 12, "test", |text| {
            lines.push(text.trim_end().to_string())
        });
        assert_eq!(lines, ["{\"a\":1}", "\u{fffd}\u{fffd}{\"b\":2}", "{\"c\":3}"]);
    }
}
