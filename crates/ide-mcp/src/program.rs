//! The program itself: it stands between the agent at its standard input and output and the server's socket.

use std::io;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_process::Supervisor;
use ide_process::tool::Helper;

use crate::link::{Hello, endpoint};
use crate::place::Place;
use crate::relay::{App, run};
use crate::{CLIENT_ARG, PROOF_VAR, THREAD_ARG};

/// How long the app may take to start and listen.
const STARTING: Duration = Duration::from_secs(30);
/// How often it is looked for meanwhile.
const LOOK: Duration = Duration::from_millis(200);

struct Installed {
    folder: PathBuf,
}

impl App for Installed {
    fn connect(&self) -> io::Result<UnixStream> {
        endpoint(&self.folder).connect()
    }

    fn start(&self, place: &Place) -> io::Result<UnixStream> {
        let env: Vec<(String, String)> = std::env::vars().collect();
        let supervisor = Supervisor::new();
        let helper = Helper {
            supervisor: &supervisor,
            env: &env,
            timeout: STARTING,
            cancel: None,
        };
        let app = place.app.to_string_lossy();
        let opened = helper.run(Path::new("/usr/bin/open"), &["-g", &app], Path::new("/"), &mut |_| {})?;
        if !opened.succeeded() {
            return Err(io::Error::other(opened.stderr));
        }
        let until = Instant::now() + STARTING;
        loop {
            match self.connect() {
                Err(_) if Instant::now() < until => std::thread::sleep(LOOK),
                done => return done,
            }
        }
    }
}

fn hello(args: &[String]) -> io::Result<Hello> {
    let mut hello = Hello {
        folder: std::env::current_dir()?,
        proof: std::env::var(PROOF_VAR).ok(),
        ..Hello::default()
    };
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        let value = args.next();
        match (arg.as_str(), value) {
            (THREAD_ARG, Some(thread)) => hello.thread = Some(thread.clone()),
            (CLIENT_ARG, Some(client)) => hello.client = Some(client.clone()),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown argument {arg}"),
                ));
            }
        }
    }
    Ok(hello)
}

/// Serves the agent until it hangs up; `args` say who it is, and the server listens in `folder`.
pub fn serve(args: &[String], folder: &Path) -> io::Result<()> {
    let app = Installed {
        folder: folder.to_path_buf(),
    };
    run(io::stdin().lock(), io::stdout(), &hello(args)?, folder, &app)
}
