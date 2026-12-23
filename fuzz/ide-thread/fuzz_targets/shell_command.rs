#![no_main]

use std::path::Path;

use ide_thread::shell::{Reading, output_files};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|command: &str| {
    let reading = Reading::of(command);
    assert!(reading.is_understood() || reading.always_asks().is_some());
    output_files(command, Path::new("/repo"));
});
