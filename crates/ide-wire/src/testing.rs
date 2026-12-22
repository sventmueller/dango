//! A server made of answers, behind the feature `testing`: it tells what its client sent.

use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{self, Receiver};

use ide_process::framing;

use crate::capability::{ORDERS, PHONE, WINDOW};
use crate::{Call, Capabilities, Incoming, Message, PROTOCOL, Reply, Welcome};

/// Serves the client at the other end of `stream` on a thread of its own as a server that offers all this build knows,
/// each call after the handshake answered by `answer`, with `None` left without one; gives the calls it heard, in
/// their order.
pub fn scripted(
    stream: UnixStream,
    answer: impl FnMut(&Call) -> Option<Reply> + Send + 'static,
) -> std::io::Result<Receiver<Call>> {
    let everything = Capabilities::core().with(&[ORDERS, PHONE, WINDOW]);
    offering(stream, everything, answer)
}

/// [`scripted`] as a server that names `offers`.
pub fn offering(
    stream: UnixStream,
    offers: Capabilities,
    mut answer: impl FnMut(&Call) -> Option<Reply> + Send + 'static,
) -> std::io::Result<Receiver<Call>> {
    let (tell, heard) = mpsc::channel();
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut writer = stream;
    std::thread::spawn(move || {
        while let Ok(Some(body)) = framing::read(&mut reader) {
            let Incoming::Call { id, call: Ok(call) } = Incoming::read(&body) else {
                return;
            };
            let reply = match &call {
                Call::Hello(_) => Some(Reply::Welcome(Welcome::new("scripted", "0", PROTOCOL, offers.clone()))),
                call => {
                    let reply = answer(call);
                    let _ = tell.send(call.clone());
                    reply
                }
            };
            if let Some(reply) = reply {
                let Ok(frame) = Message::Reply { id, reply }.to_frame() else {
                    return;
                };
                if writer.write_all(&frame).is_err() {
                    return;
                }
            }
        }
    });
    Ok(heard)
}
