//! The framed stream of a terminal (docs/phase-33.md, E496): after an attach that asked for it, both sides send frames of
//! one byte for the kind, four for the length, big-endian, and the payload. A side passes over a kind it does not know.

use std::io::{self, Read};

use serde::{Deserialize, Serialize};

/// Output the terminal's program wrote.
pub const OUTPUT: u8 = 0;
/// The terminal's size, as [`of_size`] writes it.
pub const SIZE: u8 = 1;
/// What runs in front, as JSON of [`InFront`].
pub const FRONT: u8 = 2;
/// The terminal ended; nothing follows.
pub const ENDED: u8 = 3;

/// Input for the terminal's program.
pub const INPUT: u8 = 0;
/// The size the client's view has room for, as [`of_size`] writes it.
pub const OWN_SIZE: u8 = 1;
/// The terminal takes the size of the client's view.
pub const TAKE_SIZE: u8 = 2;
/// The client is still there; a server lets go of one it hears nothing of for [`SILENCE`].
pub const ALIVE: u8 = 3;

/// How long a client may send no frame before the server lets go of it.
pub const SILENCE: std::time::Duration = std::time::Duration::from_secs(90);

/// The longest payload of a frame.
pub const MOST: usize = 1 << 20;

const HEAD: usize = 5;

/// What an attach that asks for frames says beside the size of its view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frames {
    /// At most how much of the output before the attach comes first.
    #[serde(default)]
    pub history_bytes: u32,
}

/// The payload of a [`FRONT`] frame.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InFront {
    pub front: crate::TerminalFront,
    /// Whether the program in front reads a password.
    #[serde(default)]
    pub password: bool,
}

/// `payload` as frames of `kind`: one, or as many as [`MOST`] asks for.
pub fn frames(kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut framed = Vec::with_capacity(payload.len() + HEAD);
    let mut frame = |part: &[u8]| {
        framed.push(kind);
        framed.extend(u32::try_from(part.len()).unwrap_or(0).to_be_bytes());
        framed.extend(part);
    };
    if payload.is_empty() {
        frame(payload);
    }
    payload.chunks(MOST).for_each(&mut frame);
    framed
}

/// The payload that names a size.
pub fn of_size((columns, rows): (u16, u16)) -> Vec<u8> {
    [columns.to_be_bytes(), rows.to_be_bytes()].concat()
}

/// The columns and rows `payload` names.
pub fn size_of(payload: &[u8]) -> Option<(u16, u16)> {
    let &[a, b, c, d] = payload else { return None };
    Some((u16::from_be_bytes([a, b]), u16::from_be_bytes([c, d])))
}

/// The kind and payload of the next frame, `None` where the stream ended between two.
pub fn read(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut kind = [0u8; 1];
    loop {
        match from.read(&mut kind) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let mut length = [0u8; 4];
    from.read_exact(&mut length)?;
    let length = u32::from_be_bytes(length) as usize;
    if length > MOST {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "a frame is too long"));
    }
    let mut payload = vec![0u8; length];
    from.read_exact(&mut payload)?;
    let [kind] = kind;
    Ok(Some((kind, payload)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_is_its_kind_its_length_and_its_payload() {
        assert_eq!(frames(OUTPUT, b"ls"), b"\0\0\0\0\x02ls");
        assert_eq!(frames(SIZE, &of_size((300, 40))), b"\x01\0\0\0\x04\x01\x2c\0\x28");
        assert_eq!(frames(ENDED, b""), b"\x03\0\0\0\0");
        let front = InFront {
            front: crate::TerminalFront::Agent("claude".into()),
            password: false,
        };
        assert_eq!(
            serde_json::to_string(&front).unwrap(),
            r#"{"front":{"agent":"claude"},"password":false}"#
        );
    }

    #[test]
    fn a_long_output_comes_in_frames_of_the_longest_size() {
        let output = vec![b'x'; MOST + 3];
        let framed = frames(OUTPUT, &output);
        let mut stream = framed.as_slice();
        let (_, first) = read(&mut stream).unwrap().unwrap();
        let (_, second) = read(&mut stream).unwrap().unwrap();
        assert_eq!((first.len(), second.len()), (MOST, 3));
        assert!(
            read(&mut stream).unwrap().is_none(),
            "the end between two frames is no error"
        );
    }

    #[test]
    fn a_frame_cut_short_or_too_long_is_an_error() {
        assert!(read(&mut &b"\0\0\0"[..]).is_err());
        assert!(read(&mut &b"\0\0\0\0\x05abc"[..]).is_err());
        let error = read(&mut &b"\0\xff\xff\xff\xff"[..]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    }

    #[test]
    fn a_size_reads_back_and_another_length_is_none() {
        assert_eq!(size_of(&of_size((48, 30))), Some((48, 30)));
        assert_eq!(size_of(b"\0\x30"), None);
    }
}
