//! The way a program the app starts asks the user for a password: ssh while a remote workspace connects (E25), git and
//! its ssh during a push, pull or fetch the user started (E362). The program names the app's own executable as its
//! askpass, which, started that way, asks the running app over a socket only the user can reach; the app answers from
//! the keychain or a sheet. Each connection or git operation asks with a token of its own, which [`Operations`] admits
//! only while the operation runs, has not expired and was not cancelled.

use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use ide_core::{Cancel, LockIgnoringPoison, LockRepairing};

/// The socket the helper asks at.
pub const SOCKET_VAR: &str = "IDE_ASKPASS_SOCKET";
/// Which connection or operation asks, so that another program on the Mac cannot pose as one.
pub const TOKEN_VAR: &str = "IDE_ASKPASS_TOKEN";

/// The longest question or answer taken, far beyond any ssh or git asks.
const MOST: u64 = 16 * 1024;

/// How long a helper that connected may take to write its question, which it does at once; until then the next
/// question waits.
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// The name of a process's socket, before its process number.
const SOCKET_PREFIX: &str = "askpass-";

/// The longest path of a Unix socket on macOS, without the final NUL.
const MAX_SOCKET_PATH: usize = 103;

/// Where this process listens: a socket of its own in `dir`, so that another instance of the app, as `open -n` starts
/// one, leaves it alone; in a folder of the user's temporary folder when that path is too long for a socket.
pub fn socket_path(dir: &Path) -> PathBuf {
    let name = format!("{SOCKET_PREFIX}{}", std::process::id());
    let path = dir.join(&name);
    if path.as_os_str().len() <= MAX_SOCKET_PATH {
        return path;
    }
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(dir, &mut hasher);
    let folder = format!("{:016x}", std::hash::Hasher::finish(&hasher));
    std::env::temp_dir()
        .join(&ide_core::identity().bundle_id)
        .join(folder)
        .join(name)
}

/// Removes the sockets in `dir` whose process is gone, as a quit or a crash leaves them behind; those of instances
/// that still run stay.
pub fn remove_stale(dir: &Path) {
    let Some(entries) = ide_core::diag::unless_missing("askpass", dir, std::fs::read_dir(dir)) else {
        return;
    };
    for entry in entries.flatten() {
        let pid = entry
            .file_name()
            .to_str()
            .and_then(|name| name.strip_prefix(SOCKET_PREFIX)?.parse::<u32>().ok());
        let socket = entry.file_type().is_ok_and(|kind| kind.is_socket());
        if let Some(pid) = pid
            && socket
            && pid != std::process::id()
            && !ide_core::system::exists(pid)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The helper's question on the socket.
#[doc(hidden)]
#[derive(Debug, Serialize, Deserialize)]
pub struct Request {
    pub token: String,
    pub prompt: String,
}

/// The app's answer on the socket.
#[doc(hidden)]
#[derive(Debug, Serialize, Deserialize)]
pub struct Reply {
    pub answer: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A password or a key's passphrase, typed hidden.
    Secret,
    /// Whether to trust a host key ssh has not seen, answered yes or no.
    HostKey,
    /// Anything else, such as a one-time code or git's question for a user name.
    Text,
}

/// What `prompt` asks for, by ssh's and git's wording.
pub fn kind(prompt: &str) -> Kind {
    let lower = prompt.to_lowercase();
    if lower.contains("(yes/no") {
        Kind::HostKey
    } else if lower.contains("password") || lower.contains("passphrase") {
        Kind::Secret
    } else {
        Kind::Text
    }
}

/// The variables that have ssh ask through `program`, the app's own executable, at `socket` for connection `token`.
pub fn environment(program: &Path, socket: &Path, token: &str) -> Vec<(String, String)> {
    vec![
        ("SSH_ASKPASS".into(), program.to_string_lossy().into_owned()),
        // Also where a terminal is at hand, as a program started from one inherits it.
        ("SSH_ASKPASS_REQUIRE".into(), "force".into()),
        (SOCKET_VAR.into(), socket.to_string_lossy().into_owned()),
        (TOKEN_VAR.into(), token.into()),
    ]
}

/// The variables that have git, and the ssh it starts, ask through `program` at `socket` for operation `token`.
pub fn git_environment(program: &Path, socket: &Path, token: &str) -> Vec<(String, String)> {
    let mut variables = environment(program, socket, token);
    variables.push(("GIT_ASKPASS".into(), program.to_string_lossy().into_owned()));
    variables
}

/// A new token for a connection: 16 random bytes in hex. Without `/dev/urandom` they come from std's hasher keys,
/// which the system's random source seeded, never from anything that can be guessed such as the clock.
pub fn token() -> String {
    try_token().unwrap_or_else(|_| {
        use std::hash::{BuildHasher, Hasher};
        let half = || {
            let mut hasher = std::hash::RandomState::new().build_hasher();
            hasher.write_u8(0);
            hasher.finish().to_le_bytes()
        };
        let mut bytes = [0u8; 16];
        bytes[..8].copy_from_slice(&half());
        bytes[8..].copy_from_slice(&half());
        hex(&bytes)
    })
}

/// A new token for an operation from `/dev/urandom`, or the error of reading it.
pub fn try_token() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    Ok(hex(&bytes))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Run as the askpass of ssh or git: asks the app for the answer to `prompt` and prints it; the exit status the asking
/// program reads, 1 for no answer.
pub fn helper(prompt: &str) -> i32 {
    let (Some(socket), Some(token)) = (std::env::var_os(SOCKET_VAR), std::env::var(TOKEN_VAR).ok()) else {
        return 1;
    };
    match ask(Path::new(&socket), &token, prompt) {
        Ok(Some(answer)) => {
            println!("{answer}");
            0
        }
        Ok(None) => 1,
        Err(error) => {
            eprintln!("askpass: {error}");
            1
        }
    }
}

/// Asks the app listening at `socket` what the helper of `token` asks with `prompt`, as the helper does.
pub fn ask(socket: &Path, token: &str, prompt: &str) -> io::Result<Option<String>> {
    let mut stream = UnixStream::connect(socket)?;
    let request = Request {
        token: token.into(),
        prompt: prompt.into(),
    };
    let mut line = serde_json::to_vec(&request).map_err(io::Error::other)?;
    line.push(b'\n');
    stream.write_all(&line)?;
    let mut reply = String::new();
    BufReader::new(stream.take(MOST)).read_line(&mut reply)?;
    let reply: Reply = serde_json::from_str(&reply).map_err(io::Error::other)?;
    Ok(reply.answer)
}

/// A question from a helper, answered once; dropped without an answer, it tells the asking program there is none.
pub struct Question {
    /// The connection or operation that asks.
    pub token: String,
    /// What is asked, as ssh or git words it.
    pub prompt: String,
    stream: Mutex<Option<UnixStream>>,
}

impl Question {
    pub fn answer(&self, answer: Option<String>) {
        let Some(mut stream) = self.stream.lock_ignoring_poison().take() else {
            return;
        };
        if let Ok(mut line) = serde_json::to_vec(&Reply { answer }) {
            line.push(b'\n');
            let _ = stream.write_all(&line);
        }
    }
}

impl Drop for Question {
    fn drop(&mut self) {
        self.answer(None);
    }
}

/// The app's side: listens at a socket only the user can reach and hands each question to a handler.
pub struct Listener {
    path: PathBuf,
}

impl Listener {
    /// Listens at `path`, replacing a socket an earlier process of the same number left, and hands each question to
    /// `asked` on a thread of its own.
    pub fn start(path: PathBuf, asked: impl Fn(Question) + Send + 'static) -> io::Result<Listener> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        let _ = std::fs::remove_file(&path);
        let listener = UnixListener::bind(&path)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
        std::thread::Builder::new().name("askpass".into()).spawn(move || {
            let accept = || listener.accept().map(|(stream, _)| stream);
            for stream in ide_core::accept::connections("taking questions for passwords", || false, accept) {
                if let Some(question) = read(stream) {
                    asked(question);
                }
            }
        })?;
        Ok(Listener { path })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

fn read(stream: UnixStream) -> Option<Question> {
    stream.set_read_timeout(Some(READ_TIMEOUT)).ok()?;
    let mut line = String::new();
    BufReader::new(stream.try_clone().ok()?.take(MOST))
        .read_line(&mut line)
        .ok()?;
    let request: Request = (serde_json::from_str(&line))
        .inspect_err(|error| ide_core::diag::report("askpass", format!("a question nobody can read: {error}")))
        .ok()?;
    Some(Question {
        token: request.token,
        prompt: request.prompt,
        stream: Mutex::new(Some(stream)),
    })
}

/// Where an operation goes, as a question shows it: the host and the user name the remote's URL gives.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Target {
    pub host: String,
    pub user: Option<String>,
}

impl Target {
    /// The host and user of a URL as git takes it: `scheme://[user[:password]@]host[:port]/path` or `user@host:path`;
    /// `None` for a local path.
    pub fn of_url(url: &str) -> Option<Target> {
        let url = url.trim();
        let authority = match url.split_once("://") {
            Some((scheme, rest)) if !scheme.eq_ignore_ascii_case("file") => rest.split('/').next().unwrap_or(rest),
            Some(_) => return None,
            None => {
                let (authority, _) = url.split_once(':')?;
                if authority.contains('/') {
                    return None;
                }
                authority
            }
        };
        let (user, host) = match authority.rsplit_once('@') {
            Some((user, host)) => (Some(user.split(':').next().unwrap_or(user)), host),
            None => (None, authority),
        };
        let host = match host.strip_prefix('[') {
            Some(bracketed) => bracketed.split(']').next().unwrap_or(bracketed),
            None => host.split(':').next().unwrap_or(host),
        };
        (!host.is_empty()).then(|| Target {
            host: host.to_string(),
            user: user.filter(|user| !user.is_empty()).map(str::to_string),
        })
    }
}

impl fmt::Display for Target {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.user {
            Some(user) => write!(f, "{user}@{}", self.host),
            None => f.write_str(&self.host),
        }
    }
}

/// Why a question was not admitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// No operation runs with the token: a wrong one, or one whose operation ended.
    Unknown,
    /// The operation runs longer than its questions may come.
    Expired,
    Cancelled,
}

/// What a question of a running operation is about.
#[derive(Debug, Clone)]
pub struct Admitted {
    /// Who started the operation, for the app to find where to ask.
    pub owner: u64,
    /// Where the operation goes, once it said so; empty before.
    pub target: Target,
    /// The operation's cancel, which a question the user declines requests.
    pub cancel: Cancel,
}

struct Entry {
    owner: u64,
    target: Target,
    expires: Instant,
    cancel: Cancel,
}

type Entries = Mutex<HashMap<String, Entry>>;

/// The operations that may ask now, by token; shared between the listener's thread and the app.
#[derive(Clone, Default)]
pub struct Operations(Arc<Entries>);

impl Operations {
    /// Lets one operation of `owner` ask for `lifetime` with a token of its own, until it is cancelled through
    /// `cancel` or the grant is dropped; fails when no token can be drawn.
    pub fn open(&self, owner: u64, lifetime: Duration, cancel: Cancel) -> io::Result<Grant> {
        let token = try_token()?;
        let expires = Instant::now().checked_add(lifetime).unwrap_or_else(Instant::now);
        self.0.lock_or_reset("askpass grants").insert(
            token.clone(),
            Entry {
                owner,
                target: Target::default(),
                expires,
                cancel: cancel.clone(),
            },
        );
        Ok(Grant {
            token,
            cancel,
            entries: Arc::downgrade(&self.0),
        })
    }

    /// Whether a question with `token` belongs to an operation that may ask now.
    pub fn admit(&self, token: &str) -> Result<Admitted, Refusal> {
        let entries = self.0.lock_or_reset("askpass grants");
        let entry = entries.get(token).ok_or(Refusal::Unknown)?;
        if entry.cancel.is_cancelled() {
            return Err(Refusal::Cancelled);
        }
        if Instant::now() >= entry.expires {
            return Err(Refusal::Expired);
        }
        Ok(Admitted {
            owner: entry.owner,
            target: entry.target.clone(),
            cancel: entry.cancel.clone(),
        })
    }
}

/// One operation's leave to ask, for as long as it is held.
pub struct Grant {
    token: String,
    cancel: Cancel,
    entries: Weak<Entries>,
}

impl Grant {
    pub fn token(&self) -> &str {
        &self.token
    }

    /// Says where the operation goes, which its questions show from now on.
    pub fn aim(&self, target: Target) {
        if let Some(entries) = self.entries.upgrade()
            && let Some(entry) = entries.lock_or_reset("askpass grants").get_mut(&self.token)
        {
            entry.target = target;
        }
    }

    /// Stops the operation's questions and the operation itself.
    pub fn cancel(&self) {
        self.cancel.cancel();
    }
}

impl Drop for Grant {
    fn drop(&mut self) {
        if let Some(entries) = self.entries.upgrade() {
            entries.lock_or_reset("askpass grants").remove(&self.token);
        }
    }
}

#[cfg(test)]
mod tests;
