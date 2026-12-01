//! Waiting for the answer to a request on a thread of its own, for paths whose replies block until they come.

use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;

/// Runs `wait` on a thread named `name` and hands what it gives to `then` there; when no thread starts, `then` gets
/// `failed` of the reason at once.
pub fn then_on_thread<T: Send + 'static>(
    name: &str,
    wait: impl FnOnce() -> T + Send + 'static,
    then: impl FnOnce(T) + Send + 'static,
    failed: impl FnOnce(std::io::Error) -> T,
) {
    let slot = Arc::new(Mutex::new(Some(then)));
    let theirs = slot.clone();
    let spawned = std::thread::Builder::new().name(name.into()).spawn(move || {
        let answer = wait();
        if let Some(then) = theirs.lock_ignoring_poison().take() {
            then(answer);
        }
    });
    if let Err(error) = spawned
        && let Some(then) = slot.lock_ignoring_poison().take()
    {
        then(failed(error));
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;
    use std::time::Duration;

    use super::*;

    #[test]
    fn the_answer_reaches_the_callback_on_the_named_thread() {
        let (tx, rx) = channel();
        then_on_thread(
            "reply-test",
            || 7,
            move |n| drop(tx.send((n, std::thread::current().name().map(str::to_string)))),
            |_| 0,
        );
        let (n, name) = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert_eq!((n, name.as_deref()), (7, Some("reply-test")));
    }
}
