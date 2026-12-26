//! Reading an agent's output line by line, so that one bad line ends neither the session nor the lines after it.

use std::borrow::Cow;
use std::io::{self, BufRead, Read};

use ide_process::framing::{self, Line};

/// How much room for a line the reader keeps between lines; one frame with large pictures would otherwise keep its
/// size reserved for the session's life.
const LINE_KEPT: usize = 1024 * 1024;

/// The whole lines of an agent's output, without those longer than a limit, which are reported. A library that takes a
/// reader reads them as one stream.
pub struct Lines<R> {
    reader: R,
    limit: usize,
    label: &'static str,
    line: Vec<u8>,
    /// How much of `line` was read as a stream.
    at: usize,
}

impl<R: BufRead> Lines<R> {
    /// The lines of `reader` up to `limit` bytes long, reported under `label`.
    pub fn new(reader: R, limit: usize, label: &'static str) -> Lines<R> {
        Lines {
            reader,
            limit,
            label,
            line: Vec::new(),
            at: 0,
        }
    }

    /// The next line with its line break; `None` at the end of the output.
    pub fn next_line(&mut self) -> io::Result<Option<&[u8]>> {
        if self.line.capacity() > LINE_KEPT {
            self.line = Vec::new();
        }
        self.at = 0;
        loop {
            match framing::read_line(&mut self.reader, &mut self.line, self.limit)? {
                Line::Read => return Ok(Some(&self.line)),
                Line::End => return Ok(None),
                Line::TooLong => ide_core::diag::report(
                    &format!("{}: a line of the agent was skipped", self.label),
                    format_args!("it is longer than {} bytes", self.limit),
                ),
            }
        }
    }
}

impl<R: BufRead> Read for Lines<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.at >= self.line.len() {
            if self.next_line()?.is_none() {
                return Ok(0);
            }
        }
        let n = self.line.get(self.at..).unwrap_or_default().read(buf)?;
        self.at += n;
        Ok(n)
    }
}

/// Reads `reader` line by line to its end, handing each line to `each`: one not in UTF-8 with replacement characters,
/// one longer than `limit` not at all, each reported under `label`.
pub fn read_lines(reader: impl BufRead, limit: usize, label: &'static str, mut each: impl FnMut(&str)) {
    let mut lines = Lines::new(reader, limit, label);
    loop {
        match lines.next_line() {
            Ok(Some(line)) => {
                let text = String::from_utf8_lossy(line);
                if let Cow::Owned(_) = text {
                    ide_core::diag::report(
                        &format!("{label}: a line of the agent is not UTF-8"),
                        "read with replacement characters",
                    );
                }
                each(&text);
            }
            Ok(None) => break,
            Err(error) => {
                ide_core::diag::report(&format!("{label}: reading from the agent"), error);
                break;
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
        read_lines(input, 12, "test", |text| lines.push(text.trim_end().to_string()));
        assert_eq!(lines, ["{\"a\":1}", "\u{fffd}\u{fffd}{\"b\":2}", "{\"c\":3}"]);
    }

    #[test]
    fn read_as_a_stream_an_overlong_line_is_skipped_and_the_lines_after_it_pass_whole() {
        let input: &[u8] = b"{\"a\":1}\nxxxxxxxxxxxx\n{\"b\":22}\n{\"c\":3}";
        let mut lines = Lines::new(input, 9, "test");
        let (mut out, mut buf) = (Vec::new(), [0u8; 3]);
        loop {
            let n = lines.read(&mut buf).unwrap();
            if n == 0 {
                break;
            }
            out.extend_from_slice(&buf[..n]);
        }
        assert_eq!(out, b"{\"a\":1}\n{\"b\":22}\n{\"c\":3}");
        assert_eq!(lines.read(&mut buf).unwrap(), 0);
        assert_eq!(lines.read(&mut []).unwrap(), 0);
    }
}
