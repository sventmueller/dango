//! The tools for an agent that needs no protocol between it and the app: it asks over the socket itself.

use std::io::{self, BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::catalog::{self, Tool};
use crate::link::{Answer, Asked, Hello, Outcome, Told, What, endpoint, read_line, write_line};

/// How long the app may take to list its tools, which a turn waits for.
const LISTING: Duration = Duration::from_secs(5);
/// How often a waiting call looks whether it was cancelled.
const LOOK: Duration = Duration::from_millis(200);

/// The app's tools for the agent of one thread; each call is a connection of its own, which cancelling ends.
#[derive(Debug, Clone)]
pub struct Client {
    folder: PathBuf,
    hello: Hello,
}

impl Client {
    /// The tools the app, which listens in `folder`, gives the agent of `thread` working in `root`.
    pub fn new(folder: &Path, thread: &str, root: &Path) -> Client {
        Client {
            folder: folder.to_path_buf(),
            hello: Hello {
                thread: Some(thread.to_owned()),
                client: None,
                folder: root.to_path_buf(),
                proof: None,
            },
        }
    }

    /// The folder the app listens in.
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The tools on offer, each with its description for this agent; an error while the app does not run.
    pub fn tools(&self) -> io::Result<Vec<(&'static Tool, String)>> {
        let since = std::time::Instant::now();
        match self.ask(What::Tools, &|| since.elapsed() > LISTING)? {
            Answer::Tools(listed) => Ok(listed
                .iter()
                .filter_map(|listed| {
                    let tool = catalog::find(listed["name"].as_str()?)?;
                    Some((tool, listed["description"].as_str()?.to_owned()))
                })
                .collect()),
            Answer::Called(_) => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    /// Calls the tool `name` and waits for its outcome until `cancelled`.
    pub fn call(&self, name: &str, arguments: Value, cancelled: &dyn Fn() -> bool) -> Outcome {
        let name = name.to_owned();
        match self.ask(What::Call { name, arguments }, cancelled) {
            Ok(Answer::Called(outcome)) => outcome,
            Ok(Answer::Tools(_)) => Outcome::failed("the app answered something else"),
            Err(_) if cancelled() => Outcome::failed("cancelled"),
            Err(error) => Outcome::failed(format!("the app did not answer: {error}")),
        }
    }

    fn ask(&self, what: What, cancelled: &dyn Fn() -> bool) -> io::Result<Answer> {
        let mut link = endpoint(&self.folder).connect()?;
        write_line(&mut link, &self.hello)?;
        write_line(&mut link, &Asked { id: 0, what })?;
        link.set_read_timeout(Some(LOOK))?;
        let mut reader = BufReader::new(Waiting { link, cancelled });
        match read_line::<Told>(&mut reader)? {
            Some(told) => Ok(told.answer),
            None => Err(io::ErrorKind::UnexpectedEof.into()),
        }
    }
}

/// A connection whose reads wait until something comes or the call is cancelled.
struct Waiting<'a> {
    link: std::os::unix::net::UnixStream,
    cancelled: &'a dyn Fn() -> bool,
}

impl Read for Waiting<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        loop {
            match self.link.read(into) {
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                    if (self.cancelled)() {
                        // `Interrupted` itself would make the buffered reader try again.
                        return Err(io::Error::other("cancelled"));
                    }
                }
                done => return done,
            }
        }
    }
}
