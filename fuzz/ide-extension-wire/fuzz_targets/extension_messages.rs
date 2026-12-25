#![no_main]

use std::fmt::Debug;

use ide_extension_wire::{Frame, Span, ToApp, ToService, limits};
use libfuzzer_sys::fuzz_target;
use serde::Serialize;
use serde::de::DeserializeOwned;

// The first byte picks the direction. Whatever the other side sends is a message or an error, a message keeps the
// limits and comes back the same when it is sent on, and spans taken from it lie in order within the text and name
// captures there are.
fuzz_target!(|data: &[u8]| {
    let Some((side, bytes)) = data.split_first() else { return };
    if side % 2 == 0 {
        read_all::<ToService>(bytes);
    } else {
        read_all::<ToApp>(bytes);
    }
});

fn read_all<T: Serialize + DeserializeOwned + PartialEq + Debug>(mut bytes: &[u8]) {
    while let Ok(Some(frame)) = Frame::<T>::read(&mut bytes) {
        assert!(frame.body.len() <= limits::BODY);
        let mut again = Vec::new();
        if frame.write(&mut again).is_ok() {
            assert_eq!(Frame::<T>::read(&mut again.as_slice()).unwrap().as_ref(), Some(&frame));
        }
        spans(&frame.body);
    }
}

fn spans(bytes: &[u8]) {
    let (length, captures) = (1 << 16, 32);
    let Some(spans) = Span::unpack(bytes, length, captures) else { return };
    let mut end = 0;
    for span in &spans {
        assert!(end <= span.start && span.start < span.end && span.end as usize <= length);
        assert!((span.capture as usize) < captures);
        end = span.end;
    }
    assert_eq!(Span::pack(&spans), bytes);
}
