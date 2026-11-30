//! ssh's questions while a connection opens (E25): passwords, an unknown host key, one-time codes. ssh starts the
//! program `SSH_ASKPASS` names with the question as its argument and reads the answer from its output. Tapa names
//! itself; started that way it asks the running app over a socket the app listens on, and the app answers from the
//! keychain or a sheet at the workspace's window.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// The socket the helper asks at.
pub const SOCKET_VAR: &str = "TAPA_ASKPASS_SOCKET";
/// Which connection asks, so that another program on the Mac cannot pose as one.
pub const TOKEN_VAR: &str = "TAPA_ASKPASS_TOKEN";

/// The longest question or answer taken, far beyond any ssh asks.
const MOST: u64 = 16 * 1024;

/// How long a helper that connected may take to write its question, which it does at once; until then the next
/// question waits.
const READ_TIMEOUT: Duration = Duration::from_secs(2);

/// The name of a process's socket, before its process number.
const SOCKET_PREFIX: &str = "askpass-";

/// The longest path of a Unix socket on macOS, without the final NUL (R25).
const MAX_SOCKET_PATH: usize = 103;

/// Where this process listens: a socket of its own in `dir`, so that another instance of the app, as `open -n` starts
/// one, leaves it alone; in a folder of the user's temporary folder when that path is too long for a socket (R25).
pub fn socket_path(dir: &Path) -> PathBuf {
    let name = format!("{SOCKET_PREFIX}{}", std::process::id());
    let path = dir.join(&name);
    if path.as_os_str().len() <= MAX_SOCKET_PATH {
        return path;
    }
    std::env::temp_dir().join(&term_base::identity().bundle_id).join(name)
}

/// Removes the sockets in `dir` whose process is gone, as a quit or a crash leaves them behind; those of instances
/// that still run stay.
pub fn remove_stale(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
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
            && !term_base::system::exists(pid)
        {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct Request {
    token: String,
    prompt: String,
}

#[derive(Debug, Serialize, Deserialize)]
struct Reply {
    answer: Option<String>,
}

/// What ssh asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// A password or a key's passphrase, typed hidden.
    Secret,
    /// Whether to trust a host key ssh has not seen, answered yes or no.
    HostKey,
    /// Anything else, such as a one-time code.
    Text,
}

/// What `prompt` asks for, by ssh's wording.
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

/// A new token for a connection: 16 random bytes in hex.
pub fn token() -> String {
    let mut bytes = [0u8; 16];
    if std::fs::File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .is_err()
    {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default();
        bytes[..16].copy_from_slice(&now.as_nanos().to_le_bytes());
    }
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Run as ssh's askpass: asks the app for the answer to `prompt` and prints it; the exit status ssh reads, 1 for no
/// answer.
pub fn helper(prompt: &str) -> i32 {
    let (Some(socket), Some(token)) = (std::env::var_os(SOCKET_VAR), std::env::var(TOKEN_VAR).ok()) else {
        return 1;
    };
    match ask(Path::new(&socket), &token, prompt) {
        Ok(Some(answer)) => {
            println!("{answer}");
            0
        }
        _ => 1,
    }
}

fn ask(socket: &Path, token: &str, prompt: &str) -> io::Result<Option<String>> {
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

/// A question from ssh, answered once; dropped without an answer, it tells ssh there is none.
pub struct Question {
    /// The connection that asks.
    pub token: String,
    /// What ssh asks, as it words it.
    pub prompt: String,
    stream: Mutex<Option<UnixStream>>,
}

impl Question {
    /// Answers ssh with `answer`, or with none.
    pub fn answer(&self, answer: Option<String>) {
        let Some(mut stream) = self.stream.lock().ok().and_then(|mut stream| stream.take()) else {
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
        std::thread::Builder::new()
            .name("remote-askpass".into())
            .spawn(move || {
                for stream in listener.incoming().flatten() {
                    if let Some(question) = read(stream) {
                        asked(question);
                    }
                }
            })?;
        Ok(Listener { path })
    }

    /// Where it listens.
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
    let request: Request = serde_json::from_str(&line).ok()?;
    Some(Question {
        token: request.token,
        prompt: request.prompt,
        stream: Mutex::new(Some(stream)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ssh_wording_tells_what_it_asks_for() {
        assert_eq!(kind("sven@box's password: "), Kind::Secret);
        assert_eq!(
            kind("Enter passphrase for key '/Users/x/.ssh/id_ed25519': "),
            Kind::Secret
        );
        assert_eq!(
            kind("Are you sure you want to continue connecting (yes/no/[fingerprint])? "),
            Kind::HostKey
        );
        assert_eq!(kind("Verification code: "), Kind::Text);
        assert_eq!(token().len(), 32);
        assert_ne!(token(), token());
    }

    #[test]
    fn a_question_reaches_the_app_and_its_answer_the_helper() {
        let dir = term_base::testing::scratch("remote-askpass");
        let path = dir.join("a.sock");
        let listener = Listener::start(path.clone(), |question| {
            let answer = (question.token == "t1").then(|| format!("answer to {}", question.prompt));
            question.answer(answer);
        })
        .unwrap();
        assert_eq!(
            ask(listener.path(), "t1", "password?").unwrap().as_deref(),
            Some("answer to password?")
        );
        assert_eq!(ask(listener.path(), "other", "password?").unwrap(), None);
        let silent = Listener::start(dir.join("b.sock"), drop).unwrap();
        assert_eq!(ask(silent.path(), "t1", "x").unwrap(), None, "dropped means no answer");
        drop(listener);
        assert!(!path.exists());
    }

    #[test]
    fn each_instance_has_a_socket_of_its_own_that_fits_a_socket_path() {
        let own = format!("askpass-{}", std::process::id());
        assert_eq!(socket_path(Path::new("/c")), Path::new("/c").join(&own));
        let deep = Path::new("/Users").join("a".repeat(120));
        let short = socket_path(&deep);
        assert!(short.as_os_str().len() <= MAX_SOCKET_PATH, "{}", short.display());
        assert!(short.ends_with(&own));
    }

    #[test]
    fn only_the_sockets_of_processes_that_are_gone_are_removed() {
        let dir = term_base::testing::scratch("askpass-stale");
        let own = Listener::start(socket_path(&dir), |question| question.answer(Some("own".into()))).unwrap();
        let gone = dir.join(format!("{SOCKET_PREFIX}{}", i32::MAX));
        drop(UnixListener::bind(&gone).unwrap());
        let running = dir.join(format!("{SOCKET_PREFIX}1"));
        drop(UnixListener::bind(&running).unwrap());
        let not_a_socket = dir.join(format!("{SOCKET_PREFIX}{}", i32::MAX - 1));
        std::fs::write(&not_a_socket, "").unwrap();
        remove_stale(&dir);
        assert!(!gone.exists());
        assert!(running.exists() && not_a_socket.exists());
        assert_eq!(ask(own.path(), "t", "x").unwrap().as_deref(), Some("own"));
    }

    #[test]
    fn a_client_that_says_nothing_does_not_hold_up_the_next_question() {
        let dir = term_base::testing::scratch("remote-askpass-silent");
        let listener = Listener::start(dir.join("s.sock"), |question| question.answer(Some("yes".into()))).unwrap();
        let _silent = UnixStream::connect(listener.path()).unwrap();
        let path = listener.path().to_path_buf();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(ask(&path, "t", "password?").ok().flatten()));
        let answer = rx
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("the next question is answered");
        assert_eq!(answer.as_deref(), Some("yes"));
    }
}
