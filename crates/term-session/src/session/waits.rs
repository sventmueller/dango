//! What the main thread does per event never waits for the screen's lock, which the reader thread holds while it parses
//! a batch or packs the history.

use std::sync::Arc;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use term_base::{Processes, Spawner};

use crate::input::{Key, Modifiers, MouseAction, MouseButton, MouseEvent};
use crate::session::{Options, Program, Session};

#[test]
fn keys_paste_mouse_and_focus_go_out_while_the_reader_holds_the_screen() {
    let spawner: Arc<dyn Spawner> = Arc::new(Processes::new());
    let mut options = Options::new("/tmp");
    options.program = Program::Command {
        program: "/bin/sh".into(),
        args: vec![
            "-c".into(),
            "printf '\\033[?1000h\\033[?2004hready'; stty -echo; exec cat -v".into(),
        ],
    };
    options.shell_integration = None;
    let session = Arc::new(Session::spawn(&spawner, &[], options, |_| {}).expect("the session starts"));
    let deadline = Instant::now() + Duration::from_secs(10);
    while !session.input_modes().bracketed_paste && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        session.input_modes().bracketed_paste,
        "the program switched its modes on"
    );
    let screen = session.shared.own.lock();
    let (done, finished) = channel();
    let typing = Arc::clone(&session);
    std::thread::spawn(move || {
        assert!(typing.input_modes().bracketed_paste);
        assert!(typing.key(&Key::text('k')));
        typing.paste("p");
        let click = MouseEvent {
            action: MouseAction::Press(MouseButton::Left),
            line: 0,
            column: 0,
            modifiers: Modifiers::default(),
        };
        assert!(typing.mouse(&click));
        typing.focus(true);
        typing.type_bytes("\n");
        let _ = done.send(());
    });
    let went_out = finished.recv_timeout(Duration::from_secs(2));
    drop(screen);
    assert!(went_out.is_ok(), "the input waited for the screen's lock");
    let wanted = "k^[[200~p^[[201~^[[M !!";
    let deadline = Instant::now() + Duration::from_secs(10);
    while !session.visible_text().concat().contains(wanted) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(
        session.visible_text().concat().contains(wanted),
        "{:?}",
        session.visible_text()
    );
}
