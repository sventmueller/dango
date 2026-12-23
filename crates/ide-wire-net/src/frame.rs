use std::io::{self, Read, Write};

use ide_base::framing;

/// The largest frame of the opening; the conversation after it has the limits of `ide-wire`.
const MAX_OPENING: usize = 64 * 1024;

/// Writes `body` in a frame of its own.
pub fn write_frame(writer: &mut impl Write, body: &[u8]) -> io::Result<()> {
    writer.write_all(&framing::frame(body))?;
    writer.flush()
}

/// Reads one frame of the opening, taking nothing of what follows it from `reader`; `None` when the stream ends first.
pub fn read_frame(reader: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    framing::read_unbuffered(reader, MAX_OPENING)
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
