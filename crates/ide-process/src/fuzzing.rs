//! Entry points for the fuzz targets in `fuzz/`, and the pipe the agent connections' targets read from.

use std::io::{self, BufReader, Read};

use crate::framing::{self, Line};

/// Hands out its bytes a few at a time, as a pipe does under load.
pub struct Trickle {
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

/// `bytes` as a reader gets them from a pipe: at most `step` bytes per read, into a buffer of `capacity`.
pub fn trickle(bytes: &[u8], step: usize, capacity: usize) -> BufReader<Trickle> {
    let pipe = Trickle {
        bytes: bytes.to_vec(),
        at: 0,
        step: step.max(1),
    };
    BufReader::with_capacity(capacity.max(1), pipe)
}

/// Reads `bytes` through a pipe whose pieces the first byte sizes, once as lines held to the limit the second byte
/// picks and once as framed messages. The lines must be the input's lines, each one over the limit dropped whole,
/// and every message must read back from its own frame.
pub fn framing(bytes: &[u8]) {
    let [pick, limit, rest @ ..] = bytes else {
        return;
    };
    let step = usize::from(pick % 16) + 1;
    let capacity = usize::from(pick / 16) + 1;
    lines(rest, step, capacity, usize::from(*limit));
    messages(rest, step, capacity);
}

fn lines(bytes: &[u8], step: usize, capacity: usize, limit: usize) {
    let mut reader = trickle(bytes, step, capacity);
    let mut line = Vec::new();
    let mut found: Vec<Option<Vec<u8>>> = Vec::new();
    loop {
        let read = framing::read_line(&mut reader, &mut line, limit);
        assert!(read.is_ok(), "a pipe that does not fail: {:?}", read.as_ref().err());
        match read {
            Ok(Line::Read) => found.push(Some(line.clone())),
            Ok(Line::TooLong) => {
                assert!(line.is_empty(), "a dropped line left {} bytes", line.len());
                found.push(None);
            }
            Ok(Line::End) | Err(_) => break,
        }
    }
    let expected: Vec<Option<Vec<u8>>> = bytes
        .split_inclusive(|&b| b == b'\n')
        .map(|piece| (piece.strip_suffix(b"\n").unwrap_or(piece).len() <= limit).then(|| piece.to_vec()))
        .collect();
    assert_eq!(found, expected, "lines of at most {limit} bytes");
}

fn messages(bytes: &[u8], step: usize, capacity: usize) {
    let mut reader = trickle(bytes, step, capacity);
    let mut total = 0;
    while let Ok(Some(body)) = framing::read(&mut reader) {
        total += body.len();
        assert!(total <= bytes.len(), "more bodies than bytes");
        let framed = framing::frame(&body);
        let again = framing::read(&mut &framed[..]);
        assert_eq!(
            again.ok().flatten().as_deref(),
            Some(&body[..]),
            "a body read back from its frame"
        );
    }
}
