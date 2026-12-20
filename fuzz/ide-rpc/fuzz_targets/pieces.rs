#![no_main]

use ide_rpc::pieces::{Joined, Joiner, Limits};
use libfuzzer_sys::fuzz_target;

const LIMITS: Limits = Limits { total: 4096, open: 3 };

// Whatever another side sends, what is joined stays within the limits, no message is longer than they say, and nothing
// comes out that did not go in; what does not fit is an error rather than a panic.
fuzz_target!(|data: &[u8]| {
    let mut joiner = Joiner::new(LIMITS);
    let mut reader = data;
    let mut given = 0;
    while let Ok(joined) = joiner.read(&mut reader) {
        let (begun, held) = joiner.load();
        assert!(begun <= LIMITS.open && held <= LIMITS.total);
        match joined {
            Joined::Message(body) => given += body.len(),
            Joined::Part => {}
            Joined::End => break,
        }
        assert!(given + held <= data.len(), "more bytes than came");
    }
});
