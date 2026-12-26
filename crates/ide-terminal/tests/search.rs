//! A search of a session with a long history, which goes on on a thread of its own.

#![expect(
    clippy::unwrap_used,
    reason = "test helpers, which the allow-*-in-tests settings miss"
)]

use std::sync::Arc;
use std::sync::mpsc::channel;

use ide_core::{Processes, Spawner};
use ide_terminal::{Event, FindOptions, Found, Options, Program, Session};

/// A session whose program has printed the numbers up to `last`, one per row, and ended.
fn counted(last: usize) -> Session {
    let mut options = Options::new("/tmp");
    options.program = Program::Command {
        program: "/usr/bin/seq".into(),
        args: vec!["1".into(), last.to_string()],
    };
    options.shell_integration = None;
    options.scrollback = 100_000;
    let (tell, told) = channel();
    let spawner: Arc<dyn Spawner> = Arc::new(Processes::new());
    let session = Session::spawn(&spawner, &[], options, move |event| drop(tell.send(event))).unwrap();
    while !matches!(told.recv().unwrap(), Event::Exited(_)) {}
    session
}

#[test]
fn a_long_history_answers_later_and_each_step_after_it_at_once() {
    let session = counted(60_000);
    let (tell, told) = channel();
    let asked = session
        .find("7", FindOptions::default(), false, move |found| {
            tell.send(found).unwrap()
        })
        .unwrap();
    let first = asked.unwrap_or_else(|| told.recv().unwrap());
    assert_eq!(
        first,
        Found {
            count: 10_000,
            current: Some(9_999)
        }
    );
    let next = session.find("7", FindOptions::default(), true, |_| ()).unwrap();
    assert_eq!(next.and_then(|found| found.current), Some(0));
    assert_eq!(session.selected_text().as_deref(), Some("7"));
}

#[test]
fn only_the_last_of_several_searches_answers() {
    let session = counted(60_000);
    let (tell, told) = channel();
    let mut last = None;
    for pattern in ["1", "12", "59999"] {
        let tell = tell.clone();
        last = session
            .find(pattern, FindOptions::default(), false, move |found| {
                tell.send((pattern, found.count)).unwrap();
            })
            .unwrap();
    }
    drop(tell);
    let count = last.map_or_else(|| told.recv().unwrap(), |found| ("59999", found.count));
    assert_eq!(count, ("59999", 1));
    assert!(told.recv().is_err(), "the searches before it hear nothing");
}

#[test]
fn a_cleared_screen_has_no_matches_left() {
    let session = counted(100);
    let count = || {
        let (tell, told) = channel();
        let asked = session
            .find("7", FindOptions::default(), false, move |found| {
                tell.send(found).unwrap()
            })
            .unwrap();
        asked.unwrap_or_else(|| told.recv().unwrap()).count
    };
    assert_eq!(count(), 20);
    session.clear(true);
    assert_eq!(count(), 0);
}
