//! Taking the connections of a listening socket. Taking one fails for as long as the process has no file descriptor
//! left, while the connection stays in the queue, so a loop that only tries again would keep a core busy.

use std::io;
use std::time::Duration;

/// The pause after the first failure in a row, which doubles with each further one.
const SHORTEST: Duration = Duration::from_millis(10);
/// The longest pause, after which a client that waits is still served soon.
const LONGEST: Duration = Duration::from_secs(1);

/// The connections `accept` takes, one after the other, until `ended` says after one of its calls that the listener
/// is no longer wanted. A failure is reported as `what` and followed by a pause that grows while failures follow each
/// other.
///
/// ```
/// let listener = std::net::TcpListener::bind("127.0.0.1:0")?;
/// let _client = std::net::TcpStream::connect(listener.local_addr()?)?;
/// let mut taken = ide_core::accept::connections("example", || false, || Ok(listener.accept()?.0));
/// assert!(taken.next().is_some());
/// # Ok::<(), std::io::Error>(())
/// ```
pub fn connections<S>(
    what: &str,
    ended: impl Fn() -> bool,
    accept: impl FnMut() -> io::Result<S>,
) -> impl Iterator<Item = S> {
    pausing(what, ended, accept, std::thread::sleep)
}

fn pausing<S>(
    what: &str,
    ended: impl Fn() -> bool,
    mut accept: impl FnMut() -> io::Result<S>,
    mut pause: impl FnMut(Duration),
) -> impl Iterator<Item = S> {
    let mut wait = SHORTEST;
    std::iter::from_fn(move || {
        loop {
            let taken = accept();
            if ended() {
                return None;
            }
            match taken {
                Ok(stream) => {
                    wait = SHORTEST;
                    return Some(stream);
                }
                // The client gave up or a signal came, which leaves nothing in the queue to fail again.
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::ConnectionAborted | io::ErrorKind::Interrupted
                    ) => {}
                Err(error) => {
                    crate::diag::report(what, error);
                    pause(wait);
                    wait = (wait * 2).min(LONGEST);
                }
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use super::*;

    #[test]
    fn failures_in_a_row_pause_longer_each_time_and_a_connection_starts_over() {
        let calls = Cell::new(0);
        let accept = || {
            calls.set(calls.get() + 1);
            match calls.get() {
                11 | 13 => Ok(calls.get()),
                2 => Err(io::Error::from(io::ErrorKind::ConnectionAborted)),
                _ => Err(io::Error::other("no file descriptor left")),
            }
        };
        let pauses = RefCell::new(Vec::new());
        let pause = |wait: Duration| pauses.borrow_mut().push(wait.as_millis());
        let mut taken = pausing("accept test", || calls.get() == 15, accept, pause);
        assert_eq!(taken.next(), Some(11));
        assert_eq!(pauses.take(), [10, 20, 40, 80, 160, 320, 640, 1000, 1000]);
        assert_eq!(taken.next(), Some(13));
        assert_eq!(pauses.take(), [10]);
        assert_eq!(
            taken.next(),
            None,
            "it ends once it is no longer wanted, also while taking fails"
        );
        assert_eq!(pauses.take(), [10]);
    }
}
