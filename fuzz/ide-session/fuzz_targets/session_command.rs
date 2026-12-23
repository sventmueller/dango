#![no_main]

use ide_session::Command;
use libfuzzer_sys::fuzz_target;

// A request to a session as the server reads it from a client: written again, it reads back as itself.
fuzz_target!(|data: &[u8]| {
    let Ok(command) = serde_json::from_slice::<Command>(data) else {
        return;
    };
    let written = serde_json::to_value(&command).expect("a command writes");
    let again: Command = serde_json::from_str(&written.to_string()).expect("a command this build wrote");
    assert_eq!(serde_json::to_value(&again).expect("a command writes"), written);
});
