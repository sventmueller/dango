use std::io::{self, Read, Write};

/// The largest frame of the opening; the conversation after it has the limits of `ide-wire`.
const MAX_OPENING: usize = 64 * 1024;

/// Writes `body` in the `Content-Length` frame that `ide-wire` uses too.
pub fn write_frame(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    writer.write_all(format!("Content-Length: {}\r\n\r\n", body.len()).as_bytes())?;
    writer.write_all(body)?;
    writer.flush()
}

/// Reads one frame of the opening byte by byte, so that nothing after it is taken from `reader`; `None` when the
/// stream ends first.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    read_frame_up_to(reader, MAX_OPENING)
}

/// Reads one frame of at most `limit` bytes as [`read_frame`] does, for a client that speaks `ide-wire` without its
/// crate, as the iPhone app does.
pub fn read_frame_up_to(reader: &mut impl Read, limit: usize) -> io::Result<Option<Vec<u8>>> {
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    while !header.ends_with(b"\r\n\r\n") {
        if reader.read(&mut byte)? == 0 {
            return if header.is_empty() {
                Ok(None)
            } else {
                Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "the stream ended inside a header",
                ))
            };
        }
        header.extend_from_slice(&byte);
        if header.len() > 1024 {
            return Err(invalid("the header is too long"));
        }
    }
    let text = String::from_utf8_lossy(&header);
    let length = text
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.trim().eq_ignore_ascii_case("content-length"))
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .ok_or_else(|| invalid("a frame without its length"))?;
    if length > limit {
        return Err(invalid("the frame is too long"));
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(Some(body))
}

fn invalid(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_reads_back_and_leaves_what_follows() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, b"{\"a\":1}").unwrap();
        bytes.extend_from_slice(b"rest");
        let mut reader = io::Cursor::new(bytes);
        assert_eq!(read_frame(&mut reader).unwrap().unwrap(), b"{\"a\":1}");
        let mut rest = String::new();
        reader.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "rest");
    }

    #[test]
    fn an_empty_stream_has_no_frame_and_a_huge_one_is_refused() {
        assert!(read_frame(&mut io::Cursor::new(Vec::new())).unwrap().is_none());
        let huge = format!("Content-Length: {}\r\n\r\n", MAX_OPENING + 1);
        assert!(read_frame(&mut io::Cursor::new(huge.into_bytes())).is_err());
    }
}
