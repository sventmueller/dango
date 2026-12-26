//! The connection of an open terminal: a thread that reads its frames into an inbox the main thread empties, and one
//! that sends what is typed, so the main thread never waits for the network.

use std::io;
use std::net::Shutdown;
use std::os::unix::net::UnixStream;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::frames::{self, Heard, Said};

/// How often the app gives a sign of life while nothing is typed.
const ALIVE: Duration = Duration::from_secs(20);
/// How much output waits for the main thread before the reader does.
const MOST_WAITING: usize = 4 << 20;

/// What came of the connection.
#[derive(Debug)]
pub(super) enum News {
    /// It stands; the terminal's history comes next.
    Joined,
    Heard(Heard),
    /// It ended, or never stood.
    Gone(io::Error),
}

#[derive(Default)]
struct Waiting {
    news: Vec<News>,
    bytes: usize,
    closed: bool,
}

/// The news the main thread has not taken yet.
#[derive(Default)]
pub(super) struct Inbox {
    waiting: Mutex<Waiting>,
    taken: Condvar,
}

impl Inbox {
    fn lock(&self) -> MutexGuard<'_, Waiting> {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Adds `news` once there is room; whether it is the first the main thread is to be told of, `None` once nobody
    /// takes any more.
    fn add(&self, news: News) -> Option<bool> {
        let mut waiting = self.lock();
        while waiting.bytes > MOST_WAITING && !waiting.closed {
            waiting = self.taken.wait(waiting).unwrap_or_else(PoisonError::into_inner);
        }
        if waiting.closed {
            return None;
        }
        if let News::Heard(Heard::Output(bytes)) = &news {
            waiting.bytes += bytes.len();
        }
        waiting.news.push(news);
        Some(waiting.news.len() == 1)
    }

    /// All that waits.
    pub(super) fn take(&self) -> Vec<News> {
        let mut waiting = self.lock();
        waiting.bytes = 0;
        self.taken.notify_all();
        std::mem::take(&mut waiting.news)
    }

    fn close(&self) {
        let mut waiting = self.lock();
        waiting.closed = true;
        waiting.news.clear();
        self.taken.notify_all();
    }
}

/// An open terminal; dropping it ends the connection.
pub(super) struct Stream {
    say: Sender<Said>,
    inbox: Arc<Inbox>,
    socket: Arc<Mutex<Option<UnixStream>>>,
}

impl Stream {
    /// Joins the terminal `attach` reaches, off this thread; `wake` runs on another thread whenever the inbox has news
    /// after it was empty.
    pub(super) fn open(
        attach: impl FnOnce() -> io::Result<UnixStream> + Send + 'static,
        run: impl FnOnce(Box<dyn FnOnce() + Send>),
        wake: impl Fn() + Send + 'static,
    ) -> Stream {
        let (say, said) = channel::<Said>();
        let inbox = Arc::new(Inbox::default());
        let socket = Arc::new(Mutex::new(None));
        let (theirs, shared) = (Arc::clone(&inbox), Arc::clone(&socket));
        run(Box::new(move || {
            let tell = |news| match theirs.add(news) {
                Some(first) => {
                    if first {
                        wake();
                    }
                    true
                }
                None => false,
            };
            let ended = attach().and_then(|mut stream| {
                let mut writer = stream.try_clone()?;
                *shared.lock().unwrap_or_else(PoisonError::into_inner) = Some(stream.try_clone()?);
                if !tell(News::Joined) {
                    return Ok(());
                }
                std::thread::Builder::new().name("terminal-up".into()).spawn(move || {
                    while let Some(said) = next(&said) {
                        // The shutdown below ends the reader too, which says that the terminal is gone.
                        if frames::write(&mut writer, &said).is_err() {
                            break;
                        }
                    }
                    let _ = writer.shutdown(Shutdown::Both);
                })?;
                while let Some(heard) = frames::read(&mut stream)? {
                    if !tell(News::Heard(heard)) {
                        return Ok(());
                    }
                }
                Err(io::ErrorKind::UnexpectedEof.into())
            });
            if let Err(why) = ended {
                tell(News::Gone(why));
            }
        }));
        Stream { say, inbox, socket }
    }

    pub(super) fn say(&self, said: Said) {
        // A connection that ended says so through the inbox.
        let _ = self.say.send(said);
    }

    pub(super) fn news(&self) -> Vec<News> {
        self.inbox.take()
    }
}

/// What to send next, a sign of life after a while; `None` once the terminal was closed here.
fn next(said: &std::sync::mpsc::Receiver<Said>) -> Option<Said> {
    match said.recv_timeout(ALIVE) {
        Ok(said) => Some(said),
        Err(RecvTimeoutError::Timeout) => Some(Said::Alive),
        Err(RecvTimeoutError::Disconnected) => None,
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.inbox.close();
        if let Some(socket) = self.socket.lock().unwrap_or_else(PoisonError::into_inner).take() {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}
