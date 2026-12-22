use std::sync::mpsc::channel;
use std::time::Duration;

use super::super::remote::tests::inner_with;
use super::*;

#[test]
fn a_session_a_panic_left_halfway_ends_and_says_so() {
    let (tx, rx) = channel();
    let inner = inner_with(None, Arc::new(move |_, event| drop(tx.send(event))));
    std::thread::scope(|scope| {
        let halfway = scope.spawn(|| {
            let mut shared = inner.lock();
            shared.state = State::Running;
            panic!("halfway through a change");
        });
        assert!(halfway.join().is_err());
    });
    assert!(matches!(inner.lock().state, State::Ended(_)));
    assert!(!inner.shared.is_poisoned());
    assert_eq!(inner.connection().err(), Some(Error::Ended));
    let Ok(Event::Ended(end)) = rx.recv_timeout(Duration::from_secs(5)) else {
        panic!("the end is told");
    };
    assert!(matches!(end.reason, EndReason::Failed(_)));
}
