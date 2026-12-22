#![no_main]

use ide_process::framing;
use ide_wire::{Call, Event, Incoming, Message};
use libfuzzer_sys::fuzz_target;

// A frame's body as either side reads it: a request, a notification or a refusal written again, alone and in its frame,
// reads back as itself, and what is none of them says why with a code.
fuzz_target!(|data: &[u8]| {
    let read = Incoming::read(data);
    let message = match read.clone() {
        Incoming::Call { id, call: Ok(call) } if !matches!(call, Call::Unknown(_)) => Message::Call { id, call },
        Incoming::Event(event) if !matches!(event, Event::Unknown(_)) => Message::Event(event),
        Incoming::Refused(why) => Message::Refused(why),
        Incoming::Call { call: Err(why), .. } | Incoming::Invalid(why) => {
            assert!(!why.code.is_empty(), "{why:?}");
            return;
        }
        // An unknown method has only its name left, and a result says what it is only beside its call.
        Incoming::Call { .. } | Incoming::Event(_) | Incoming::Reply { .. } => return,
    };
    let body = message.to_body().expect("a message this build read");
    assert_eq!(Incoming::read(&body), read);
    let frame = message.to_frame().expect("a message this build read");
    let mut reader = frame.as_slice();
    let framed = framing::read(&mut reader).expect("a frame this build wrote");
    assert_eq!(framed, Some(body));
    assert!(reader.is_empty(), "{} bytes behind the frame", reader.len());
});
