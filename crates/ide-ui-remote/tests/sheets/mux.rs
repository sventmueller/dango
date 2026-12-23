//! A master connection as far as ssh's clients ask one through its control socket (OpenSSH's PROTOCOL.mux): it says
//! it is alive, and each session it opens ends at once with an exit status of 3; a server is never reached.
#![expect(clippy::expect_used, reason = "test support: a failure is the test's report")]

use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;

const HELLO: u32 = 0x0000_0001;
const VERSION: u32 = 4;
const NEW_SESSION: u32 = 0x1000_0002;
const ALIVE_CHECK: u32 = 0x1000_0004;
const FAILURE: u32 = 0x8000_0003;
const EXIT_MESSAGE: u32 = 0x8000_0004;
const ALIVE: u32 = 0x8000_0005;
const SESSION_OPENED: u32 = 0x8000_0006;
const SESSION: u32 = 1;
/// What every session there ends with.
const EXIT: u32 = 3;

/// Answers at the control socket `path` from now on, as long as the test runs.
pub(crate) fn serve(path: &Path) {
    let listener = UnixListener::bind(path).expect("the control socket is free");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            std::thread::spawn(move || {
                let _ = client(stream);
            });
        }
    });
}

fn client(mut stream: UnixStream) -> io::Result<()> {
    send(&mut stream, &[HELLO, VERSION], None)?;
    loop {
        let message = receive(&mut stream)?;
        let word = |at: usize| {
            message
                .get(at..at + 4)
                .map_or(0, |bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
        };
        let (kind, request) = (word(0), word(4));
        match kind {
            HELLO => {}
            ALIVE_CHECK => send(&mut stream, &[ALIVE, request, std::process::id()], None)?,
            NEW_SESSION => {
                send(&mut stream, &[SESSION_OPENED, request, SESSION], None)?;
                return send(&mut stream, &[EXIT_MESSAGE, SESSION, EXIT], None);
            }
            _ => return send(&mut stream, &[FAILURE, request], Some("not in this test")),
        }
    }
}

fn send(stream: &mut UnixStream, words: &[u32], text: Option<&str>) -> io::Result<()> {
    let mut body: Vec<u8> = words.iter().flat_map(|word| word.to_be_bytes()).collect();
    if let Some(text) = text {
        body.extend(length(text.len()).to_be_bytes());
        body.extend(text.as_bytes());
    }
    stream.write_all(&length(body.len()).to_be_bytes())?;
    stream.write_all(&body)
}

fn length(len: usize) -> u32 {
    u32::try_from(len).expect("a short message")
}

fn receive(stream: &mut UnixStream) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    stream.read_exact(&mut length)?;
    let mut message = vec![0; u32::from_be_bytes(length) as usize];
    stream.read_exact(&mut message)?;
    Ok(message)
}
