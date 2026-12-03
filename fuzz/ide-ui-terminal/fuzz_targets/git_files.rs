#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    ide_ui_terminal::fuzzing::git_files(data);
});
