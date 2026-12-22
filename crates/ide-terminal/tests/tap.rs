//! What a session's tap hears of its program and whether its emulator answers the program's questions.

#[expect(
    dead_code,
    reason = "the harness is shared with the session tests, which use the rest of it"
)]
mod common;

use common::{Harness, command, temporary};

const ASK_CURSOR: &str = "sleep 0.3; stty -echo -icanon; printf '\\033[6n'; if read -t 1 -d R reply; then echo ANSWERED; else echo SILENT; fi";

#[test]
fn the_tap_hears_the_programs_output_as_it_came() {
    let dir = temporary("tap-output");
    let heard = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut options = command("/bin/sh", &["-c", "printf 'one\\033[1mtwo\\n'"], &dir);
    let sink = std::sync::Arc::clone(&heard);
    options.tap = Some(ide_terminal::Tap::new(move |bytes| {
        sink.lock().unwrap().extend_from_slice(bytes)
    }));
    let mut harness = Harness::start(options, &dir);
    assert!(harness.wait_until(|_| String::from_utf8_lossy(&heard.lock().unwrap()).contains("one\x1b[1mtwo")));
}

#[test]
fn the_emulator_answers_unless_told_not_to() {
    let dir = temporary("tap-answers");
    let mut answering = Harness::start(command("/bin/bash", &["-c", ASK_CURSOR], &dir), &dir);
    assert!(
        answering.wait_until(|h| h.screen_has("ANSWERED")),
        "{:?}",
        answering.session.visible_text()
    );

    let mut silent = Harness::start(command("/bin/bash", &["-c", ASK_CURSOR], &dir), &dir);
    silent.session.set_answers(false);
    assert!(
        silent.wait_until(|h| h.screen_has("SILENT")),
        "{:?}",
        silent.session.visible_text()
    );
}
