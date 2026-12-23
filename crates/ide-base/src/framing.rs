//! The framing the Language Server Protocol and the Debug Adapter Protocol share on a process's standard streams: each
//! message is a header block with its byte length, a blank line, then the JSON. Also the capped line reading that
//! line-based protocols use.

use std::io::{self, BufRead, Read};

/// The largest frame accepted; a header claiming more means the stream is broken.
pub const MAX_MESSAGE: usize = 256 * 1024 * 1024;

/// The space set aside for a message body before its bytes arrive.
const FIRST_SPACE: usize = 1024 * 1024;

/// The longest header line kept; a longer line is no header but output the server printed by mistake.
const MAX_HEADER_LINE: usize = 64 * 1024;

/// What [`read_line`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Line {
    /// A line, in the buffer with its newline; the last one of a stream may lack it.
    Read,
    /// A line longer than the limit, read up to its newline and dropped; the buffer is empty.
    TooLong,
    /// The stream ended before another line.
    End,
}

/// Reads one line into `line`, which it empties first; a line of more than `limit` bytes before its newline is consumed
/// to its end and dropped, so that one runaway line costs neither the memory nor the lines after it.
pub fn read_line(reader: &mut impl BufRead, line: &mut Vec<u8>, limit: usize) -> io::Result<Line> {
    line.clear();
    let mut too_long = false;
    let mut any = false;
    loop {
        let available = match reader.fill_buf() {
            Ok(available) => available,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        if available.is_empty() {
            return Ok(match (any, too_long) {
                (false, _) => Line::End,
                (true, true) => Line::TooLong,
                (true, false) => Line::Read,
            });
        }
        any = true;
        let newline = available.iter().position(|&b| b == b'\n');
        let take = newline.map_or(available.len(), |at| at + 1);
        if !too_long && line.len() + take - usize::from(newline.is_some()) > limit {
            too_long = true;
            line.clear();
        }
        if !too_long {
            line.extend_from_slice(available.get(..take).unwrap_or(available));
        }
        reader.consume(take);
        if newline.is_some() {
            return Ok(if too_long { Line::TooLong } else { Line::Read });
        }
    }
}

/// The header of a frame that holds one part of a message.
const PART: &str = "Message-Part";

/// What a frame's header says of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Head {
    /// The bytes of the body behind it.
    pub length: usize,
    /// What [`part`] wrote of the message the body is a part of, for a frame that holds no whole one.
    pub part: Option<String>,
}

/// The next message body, or `None` when the stream ends between messages.
pub fn read(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let Some(head) = read_head(reader)? else {
        return Ok(None);
    };
    let mut body = Vec::new();
    read_body(reader, head.length, &mut body)?;
    Ok(Some(body))
}

/// The header of the next frame, whose body follows in `reader`, or `None` when the stream ends between frames.
///
/// Output before a header that is not one is skipped, as some servers print stray lines to standard output: lines
/// without a colon, overlong lines, and a block of lines with colons that ends without `Content-Length`.
pub fn read_head(reader: &mut impl BufRead) -> io::Result<Option<Head>> {
    let (mut length, mut part) = (None, None);
    let mut line = Vec::new();
    loop {
        let text = match read_line(reader, &mut line, MAX_HEADER_LINE)? {
            Line::End if length.is_some() => {
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the stream ended inside a header",
                ));
            }
            Line::End => return Ok(None),
            Line::TooLong if length.is_some() => return Err(invalid("a header line that is too long")),
            Line::TooLong => continue,
            Line::Read => String::from_utf8_lossy(&line),
        };
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            match length {
                Some(length) => return Ok(Some(Head { length, part })),
                None => {
                    part = None;
                    continue;
                }
            }
        }
        let Some((name, value)) = text.split_once(':') else {
            if length.is_some() {
                return Err(invalid("a header line without a colon"));
            }
            continue;
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let n: usize = value
                .trim()
                .parse()
                .map_err(|_| invalid("Content-Length is not a number"))?;
            if n > MAX_MESSAGE {
                return Err(invalid("the message is too large"));
            }
            length = Some(n);
        } else if name.trim().eq_ignore_ascii_case(PART) {
            part = Some(value.trim().to_owned());
        }
    }
}

/// The longest header block [`read_unbuffered`] takes, which reads what this workspace writes and no stray output.
const MAX_HEAD: usize = 1024;

/// Reads one frame of at most `most` bytes, taking from `reader` nothing of what follows it, for a stream that carries
/// something else after its messages; `None` when the stream ends first.
pub fn read_unbuffered(reader: &mut impl Read, most: usize) -> io::Result<Option<Vec<u8>>> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    while !header.ends_with(b"\r\n\r\n") {
        let read = match reader.read(&mut byte) {
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            read => read?,
        };
        if read == 0 {
            return match header.is_empty() {
                true => Ok(None),
                false => Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the stream ended inside a header",
                )),
            };
        }
        header.extend_from_slice(&byte);
        if header.len() > MAX_HEAD {
            return Err(invalid("the header is too long"));
        }
    }
    let length = String::from_utf8_lossy(&header)
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .ok_or_else(|| invalid("a frame without its length"))?;
    if length > most {
        return Err(invalid("the frame is too long"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Reads a body of `length` bytes onto the end of `body`.
pub fn read_body(reader: &mut impl BufRead, length: usize, body: &mut Vec<u8>) -> io::Result<()> {
    // The header alone is no reason to set aside up to MAX_MESSAGE; the body grows with what really arrives.
    body.reserve(length.min(FIRST_SPACE));
    let read = Read::take(&mut *reader, u64::try_from(length).unwrap_or(u64::MAX)).read_to_end(body)?;
    if read < length {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the stream ended inside a message",
        ));
    }
    Ok(())
}

/// `body` with its header, ready to write in one piece.
pub fn frame(body: &[u8]) -> Vec<u8> {
    headed(&format!("Content-Length: {}\r\n\r\n", body.len()), body)
}

/// A frame whose `body` is the part of a message that `part` says.
pub fn part(part: &str, body: &[u8]) -> Vec<u8> {
    headed(
        &format!("Content-Length: {}\r\n{PART}: {part}\r\n\r\n", body.len()),
        body,
    )
}

/// Where the body of `frame`, which [`frame`] made, begins.
pub fn body_start(frame: &[u8]) -> Option<usize> {
    let end = frame
        .windows(4)
        .take(MAX_HEADER_LINE)
        .position(|four| four == b"\r\n\r\n")?;
    Some(end + 4)
}

fn headed(header: &str, body: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(header.len() + body.len());
    bytes.extend_from_slice(header.as_bytes());
    bytes.extend_from_slice(body);
    bytes
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why.to_string())
}

#[cfg(test)]
mod tests {
    use std::io::{BufReader, Read};

    use super::*;

    /// Hands out its bytes a few at a time, as a pipe does under load.
    struct Trickle {
        bytes: Vec<u8>,
        at: usize,
        step: usize,
    }

    impl Read for Trickle {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.step.min(buf.len()).min(self.bytes.len() - self.at);
            buf[..n].copy_from_slice(&self.bytes[self.at..self.at + n]);
            self.at += n;
            Ok(n)
        }
    }

    fn trickle(bytes: Vec<u8>, step: usize) -> BufReader<Trickle> {
        BufReader::with_capacity(4, Trickle { bytes, at: 0, step })
    }

    #[test]
    fn a_frame_read_unbuffered_leaves_what_follows() {
        let mut bytes = frame(b"{\"a\":1}");
        bytes.extend_from_slice(b"rest");
        let mut reader = io::Cursor::new(bytes);
        assert_eq!(read_unbuffered(&mut reader, 7).unwrap().unwrap(), b"{\"a\":1}");
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "rest");
        let too_long = read_unbuffered(&mut io::Cursor::new(frame(b"{\"a\":1}")), 6);
        assert_eq!(too_long.unwrap_err().kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn messages_arriving_in_pieces_are_put_back_together() {
        let first = r#"{"jsonrpc":"2.0","method":"a"}"#;
        let second = r#"{"jsonrpc":"2.0","method":"b"}"#;
        let mut bytes = frame(first.as_bytes());
        bytes.extend(frame(second.as_bytes()));
        for step in [1, 2, 3, 7, 64] {
            let mut reader = trickle(bytes.clone(), step);
            assert_eq!(read(&mut reader).unwrap().unwrap(), first.as_bytes());
            assert_eq!(read(&mut reader).unwrap().unwrap(), second.as_bytes());
            assert_eq!(read(&mut reader).unwrap(), None);
        }
    }

    #[test]
    fn the_length_counts_bytes_so_multibyte_text_survives() {
        let body = r#"{"text":"Grüße 😀 ∑"}"#;
        assert_ne!(body.len(), body.chars().count());
        let mut reader = trickle(frame(body.as_bytes()), 1);
        assert_eq!(read(&mut reader).unwrap().unwrap(), body.as_bytes());
    }

    #[test]
    fn other_headers_and_their_case_do_not_matter() {
        let bytes = b"content-length: 2\r\nContent-Type: application/vscode-jsonrpc; charset=utf-8\r\n\r\n{}".to_vec();
        assert_eq!(read(&mut trickle(bytes, 5)).unwrap().unwrap(), b"{}");
    }

    #[test]
    fn a_part_says_of_which_message_it_is_and_reads_as_any_body() {
        let mut bytes = part("7 12", b"half");
        bytes.extend(frame(b"{}"));
        let mut reader = trickle(bytes.clone(), 3);
        let head = read_head(&mut reader).unwrap().unwrap();
        assert_eq!((head.length, head.part.as_deref()), (4, Some("7 12")));
        let mut body = b"first ".to_vec();
        read_body(&mut reader, head.length, &mut body).unwrap();
        assert_eq!(body, b"first half", "onto what came before");
        let whole = read_head(&mut reader).unwrap().unwrap();
        assert_eq!(whole, Head { length: 2, part: None });
        assert_eq!(read(&mut trickle(bytes, 3)).unwrap().unwrap(), b"half");
        let framed = frame(b"a\r\n\r\nb");
        assert_eq!(&framed[body_start(&framed).unwrap()..], b"a\r\n\r\nb");
    }

    #[test]
    fn stray_lines_before_a_message_are_skipped() {
        let mut bytes = b"\r\nnode warning printed to stdout\n".to_vec();
        bytes.extend(frame(b"{}"));
        assert_eq!(read(&mut trickle(bytes, 3)).unwrap().unwrap(), b"{}");
    }

    #[test]
    fn stray_lines_with_a_colon_and_a_blank_line_are_skipped_up_to_the_next_header() {
        let mut bytes = b"warning: something odd\n\nnote: twice\r\n\r\n".to_vec();
        bytes.extend(frame(b"{}"));
        bytes.extend(b"Content-Type: x\r\n\r\n{}");
        let mut reader = trickle(bytes, 3);
        assert_eq!(read(&mut reader).unwrap().unwrap(), b"{}");
        assert_eq!(read(&mut reader).unwrap(), None);
    }

    #[test]
    fn an_overlong_stray_line_is_skipped_without_keeping_it() {
        let mut bytes = vec![b'x'; MAX_HEADER_LINE + 10];
        bytes.extend(b": not a header\n");
        bytes.extend(frame(b"[1]"));
        assert_eq!(read(&mut trickle(bytes, 4096)).unwrap().unwrap(), b"[1]");
        let mut long_header = b"Content-Length: 2\r\n".to_vec();
        long_header.extend(vec![b'y'; MAX_HEADER_LINE + 1]);
        long_header.extend(b"\r\n\r\n{}");
        assert!(read(&mut trickle(long_header, 4096)).is_err());
    }

    #[test]
    fn lines_are_capped_and_the_last_may_lack_its_newline() {
        let mut reader = trickle(b"short\nwaytoolong\ncut off".to_vec(), 3);
        let mut line = Vec::new();
        assert_eq!(read_line(&mut reader, &mut line, 5).unwrap(), Line::Read);
        assert_eq!(line, b"short\n");
        assert_eq!(read_line(&mut reader, &mut line, 5).unwrap(), Line::TooLong);
        assert!(line.is_empty());
        assert_eq!(read_line(&mut reader, &mut line, 8).unwrap(), Line::Read);
        assert_eq!(line, b"cut off");
        assert_eq!(read_line(&mut reader, &mut line, 8).unwrap(), Line::End);
        let mut overlong_at_the_end = trickle(b"0123456789".to_vec(), 4);
        assert_eq!(
            read_line(&mut overlong_at_the_end, &mut line, 5).unwrap(),
            Line::TooLong
        );
        assert_eq!(read_line(&mut overlong_at_the_end, &mut line, 5).unwrap(), Line::End);
    }

    #[test]
    fn a_broken_header_is_an_error_not_a_hang() {
        let huge = format!("Content-Length: {}\r\n\r\n", MAX_MESSAGE + 1).into_bytes();
        assert!(read(&mut trickle(huge, 4)).is_err());
        let cut = b"Content-Length: 10\r\n\r\n{}".to_vec();
        assert!(read(&mut trickle(cut, 4)).is_err());
        let cut_header = b"Content-Length: 10\r\n".to_vec();
        assert!(read(&mut trickle(cut_header, 4)).is_err());
    }
}
