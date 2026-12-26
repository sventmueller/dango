//! GitHub Copilot through its official language server, `@github/copilot-language-server` from npm (E91): inline
//! completions at the caret, next edits elsewhere through `textDocument/copilotInlineEdit`, and the sign-in with
//! GitHub's device flow, which the server runs itself. The code goes to GitHub (R15).
//!
//! The server runs through `ide_lsp::Server`, so the supervisor owns its process and it gets the login shell's
//! environment; the provider keeps it told about the documents it asks for, so the editor needs no extra sync.

mod account;
pub(crate) mod answer;
mod position;

use ide_core::LockIgnoringPoison;
use std::collections::VecDeque;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use ide_lsp::lsp_types::{ShowDocumentResult, Uri};
use ide_lsp::{Event, Install, Server, ServerConfig, Status, Tool};
use ide_process::{Kind, Supervisor, tool};
use serde_json::{Value, json};

pub use account::{Account, DeviceCode, SignIn};

use crate::{Cancel, Error, Request, on_own_thread, texts};

/// The program the package brings.
const PROGRAM: &str = "copilot-language-server";

/// The server's own folder in the app's tools folder before tools were pinned.
const FOLDER: &str = "copilot";

/// The first major version of node every release of which runs the server; its native program is for older ones.
const NODE_MAJOR: u32 = 23;

/// What the app installs on request, with `ide_lsp::Installer`, into its tools folder.
pub const INSTALL: Install = Install::Tool(Tool::Copilot);

/// How many documents the server is kept told about; the one asked about longest ago is closed first.
const OPEN_DOCUMENTS: usize = 10;

/// How often the account is asked for while the user signs in on GitHub's page.
const POLL: Duration = Duration::from_secs(3);

/// The command that ends the device flow, when `signIn` did not name one.
const FINISH_DEVICE_FLOW: &str = "github.copilot.finishDeviceFlow";

const CHECKING: &str = "asking for the Copilot account";
const FINISHING: &str = "finishing the Copilot sign-in";

/// The server's program: installed into `tools` (the app's tools folder), else on the login shell's PATH in `env`.
pub fn find(tools: &Path, env: &[(String, String)]) -> Option<PathBuf> {
    ide_lsp::installed_program(tools, Tool::Copilot).or_else(|| tool::which(PROGRAM, tool::var(env, "PATH")))
}

/// Where the app installed the server in `tools` before tools were pinned: in a folder of its own, and beside the other
/// npm servers.
fn prefixes(tools: &Path) -> [PathBuf; 2] {
    [tools.join(FOLDER), tools.to_path_buf()]
}

/// What is reported as failed when an optional package stays.
const UNUSED: &str = "removing an unused Copilot package";

/// Removes the optional packages that completions do not use from an installation of the server in `tools` from before
/// tools were pinned, the native program only where the node found has the major version `node` to run the server
/// without it.
pub fn remove_unused_packages(tools: &Path, node: Option<u32>) {
    for prefix in prefixes(tools) {
        let folder = prefix.join("node_modules/@github");
        let packages = ide_core::diag::unless_missing(UNUSED, &folder, std::fs::read_dir(&folder));
        for package in packages.into_iter().flatten().flatten() {
            let name = package.file_name();
            if is_unused(&name.to_string_lossy(), node)
                && let Err(error) = std::fs::remove_dir_all(package.path())
            {
                ide_core::diag::report(UNUSED, error);
            }
        }
    }
}

/// Whether the package `name` of `@github`, such as `copilot-sdk-darwin-arm64`, is one the server runs without.
fn is_unused(name: &str, node: Option<u32>) -> bool {
    let of_a_system = |rest: &str| {
        ["darwin-", "linux-", "win32-"]
            .iter()
            .any(|system| rest.starts_with(system))
    };
    if let Some(native) = name.strip_prefix("copilot-language-server-") {
        return of_a_system(native) && node.is_some_and(|major| major >= NODE_MAJOR);
    }
    let Some(agent) = name.strip_prefix("copilot-") else {
        return false;
    };
    of_a_system(agent.strip_prefix("sdk-").unwrap_or(agent))
}

/// What the server's events and the provider's threads share.
struct Shared {
    account: Mutex<Account>,
    on_account: Box<dyn Fn(Account) + Send + Sync>,
    /// The command the last `signIn` sent along, which ends the device flow.
    finish: Mutex<Option<Value>>,
    supervisor: Supervisor,
    env: Vec<(String, String)>,
    closed: AtomicBool,
}

impl Shared {
    fn account(&self) -> Account {
        self.account.lock_ignoring_poison().clone()
    }

    fn set(&self, account: Account) {
        let changed = {
            let mut current = self.account.lock_ignoring_poison();
            let changed = *current != account;
            *current = account.clone();
            changed
        };
        if changed {
            (self.on_account)(account);
        }
    }

    fn event(&self, event: Event) {
        match event {
            Event::Status(Status::Failed) => self.set(Account::Unavailable(texts::copilot_down())),
            Event::ShowDocument {
                uri,
                external: true,
                reply,
                ..
            } => reply.send(ShowDocumentResult {
                success: self.open_url(&uri),
            }),
            _ => {}
        }
    }

    /// Opens GitHub's sign-in page in the user's browser, where the server asks for it during the device flow.
    fn open_url(&self, url: &Uri) -> bool {
        if !matches!(url.scheme().map(|s| s.as_str()), Some("https" | "http")) {
            return false;
        }
        let mut command = Command::new("/usr/bin/open");
        command
            .arg(url.as_str())
            .env_clear()
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        match self.supervisor.spawn(command, Kind::Tool, "open") {
            Ok(_) => true,
            Err(error) => {
                ide_core::diag::report("opening GitHub's sign-in page for Copilot", error);
                false
            }
        }
    }
}

/// Copilot for one project root, which must be trusted; dropping it stops the server.
pub struct Copilot {
    core: Arc<Core>,
    /// Predictions in the order they were asked for, on a thread of the provider's: telling the server the text
    /// costs time with a large document, which the caller does not wait for.
    jobs: Sender<Job>,
}

type Job = Box<dyn FnOnce() + Send>;

struct Core {
    server: Server,
    shared: Arc<Shared>,
    /// The documents the server knows, with the version it was told, the one asked about last at the back.
    documents: Mutex<VecDeque<(Uri, i32)>>,
}

impl Copilot {
    /// Starts `program` (see [`find`]) through `supervisor` with `env`, the login shell's environment, for the
    /// project at `root`; `on_account` hears every change of the account, on a thread of the provider's.
    pub fn start(
        supervisor: &Supervisor,
        program: &Path,
        root: &Path,
        env: Vec<(String, String)>,
        on_account: impl Fn(Account) + Send + Sync + 'static,
    ) -> io::Result<Copilot> {
        let shared = Arc::new(Shared {
            account: Mutex::new(Account::Starting),
            on_account: Box::new(on_account),
            finish: Mutex::new(None),
            supervisor: supervisor.clone(),
            env: env.clone(),
            closed: AtomicBool::new(false),
        });
        let mut config = ServerConfig::new("Copilot", program, root, env);
        config.args = vec!["--stdio".into()];
        let version = ide_product::VERSION;
        config.initialization_options = Some(json!({
            "editorInfo": {"name": ide_product::NAME, "version": version},
            "editorPluginInfo": {"name": ide_product::NAME, "version": version},
        }));
        let events = shared.clone();
        let server = Server::start(supervisor, config, move |event| events.event(event))?;
        let (jobs, queue) = channel::<Job>();
        std::thread::Builder::new()
            .name("copilot-predict".into())
            .spawn(move || {
                ide_core::priority::set_qos(ide_core::priority::Qos::UserInitiated);
                queue.into_iter().for_each(|job| job());
            })?;
        let starting = (server.clone(), shared.clone());
        let started = ide_core::thread::detach("copilot-start", move || {
            let (server, shared) = starting;
            if server.wait_until_running(Duration::from_secs(60)) {
                check(&server, &shared);
            }
        });
        if let Err(unstarted) = started {
            ide_core::diag::report("thread copilot-start", &unstarted.error);
        }
        let core = Arc::new(Core {
            server,
            shared,
            documents: Mutex::new(VecDeque::new()),
        });
        Ok(Copilot { core, jobs })
    }

    /// The account as last reported.
    pub fn account(&self) -> Account {
        self.core.shared.account()
    }

    /// Asks the server for the account again; the answer arrives through `on_account` if it changed.
    pub fn check(&self) {
        check(&self.core.server, &self.core.shared);
    }

    /// Starts the device flow: `reply` gets the code to show, or the user already signed in.
    pub fn sign_in(&self, reply: impl FnOnce(Result<SignIn, Error>) + Send + 'static) {
        self.core.sign_in(reply);
    }

    /// Ends the device flow once the user entered the code: the server opens GitHub's page, and the account is asked
    /// for until the user is signed in, the code expired or `cancel` is cancelled; changes arrive through
    /// `on_account`.
    pub fn finish_sign_in(&self, cancel: Cancel) {
        self.core.finish_sign_in(cancel);
    }

    /// Signs the user out of Copilot on this Mac; `reply` hears off the caller's thread whether that went well.
    pub fn sign_out(&self, reply: impl FnOnce(Result<(), Error>) + Send + 'static) {
        self.core.sign_out(reply);
    }
}

impl Core {
    fn sign_in(&self, reply: impl FnOnce(Result<SignIn, Error>) + Send + 'static) {
        let shared = self.shared.clone();
        self.ask("signIn", reply, move |value| {
            let (sign_in, command) = account::sign_in(&value).ok_or_else(|| Error::Malformed(value.to_string()))?;
            match &sign_in {
                SignIn::Already { user } => shared.set(Account::SignedIn { user: user.clone() }),
                SignIn::Device(_) => *shared.finish.lock_ignoring_poison() = command,
            }
            Ok(sign_in)
        });
    }

    fn finish_sign_in(&self, cancel: Cancel) {
        let command = self
            .shared
            .finish
            .lock_ignoring_poison()
            .take()
            .unwrap_or_else(|| json!({"command": FINISH_DEVICE_FLOW}));
        let params = json!({
            "command": command.get("command").cloned().unwrap_or_else(|| json!(FINISH_DEVICE_FLOW)),
            "arguments": command.get("arguments").cloned().unwrap_or_else(|| json!([])),
        });
        let shared = self.shared.clone();
        let sent = self
            .server
            .request_value("workspace/executeCommand", params, move |answer| match answer {
                Ok(value) if value.get("status").is_some() => shared.set(account::status(&value)),
                Ok(_) => {}
                Err(error) => ide_core::diag::report(FINISHING, error),
            });
        if let Err(error) = sent {
            ide_core::diag::report(FINISHING, error);
        }
        let server = self.server.clone();
        let shared = self.shared.clone();
        if let Err(unstarted) = ide_core::thread::detach("copilot-sign-in", move || poll(&server, &shared, &cancel)) {
            ide_core::diag::report("thread copilot-sign-in", &unstarted.error);
        }
    }

    fn sign_out(&self, reply: impl FnOnce(Result<(), Error>) + Send + 'static) {
        let shared = self.shared.clone();
        self.ask("signOut", reply, move |_| {
            shared.set(Account::NeedsSignIn);
            Ok(())
        });
    }

    /// Asks the server `method` and hands `reply` what `read` makes of the answer, or why there is none.
    fn ask<R: Send + 'static>(
        &self,
        method: &str,
        reply: impl FnOnce(Result<R, Error>) + Send + 'static,
        read: impl FnOnce(Value) -> Result<R, Error> + Send + 'static,
    ) {
        let reply = Arc::new(Mutex::new(Some(reply)));
        let answer = reply.clone();
        let down = self.is_down();
        let sent = self.server.request_value(method, json!({}), move |result| {
            let outcome = result.map_err(|e| error_of(e, down)).and_then(read);
            if let Some(reply) = answer.lock_ignoring_poison().take() {
                reply(outcome);
            }
        });
        if let Err(error) = sent {
            let error = error_of(error, self.is_down());
            if let Some(reply) = reply.lock_ignoring_poison().take() {
                on_own_thread(move || reply(Err(error)));
            }
        }
    }

    fn is_down(&self) -> bool {
        matches!(
            self.server.status(),
            Status::Failed | Status::Stopped | Status::Stopping
        )
    }

    /// Tells the server the request's text, opening or changing the document, and returns its version.
    fn sync(&self, request: &Request, uri: &Uri) -> i32 {
        let version = i32::try_from(request.revision).unwrap_or(i32::MAX);
        let mut documents = self.documents.lock_ignoring_poison();
        let known = documents
            .iter()
            .position(|(u, _)| u == uri)
            .and_then(|i| documents.remove(i));
        let changed = match (self.server.text(uri), known) {
            (Some(old), Some((_, told))) if old == request.text && told == version => Ok(()),
            (Some(old), Some(_)) => self
                .server
                .change(uri, version, &[position::change(&old, &request.text)]),
            _ => Err(ide_lsp::Error::NotOpen),
        };
        if changed.is_err() {
            self.server.open(uri, &request.language, version, request.text.as_str());
        }
        documents.push_back((uri.clone(), version));
        while documents.len() > OPEN_DOCUMENTS {
            if let Some((old, _)) = documents.pop_front() {
                self.server.close(&old);
            }
        }
        version
    }
}

impl Drop for Copilot {
    fn drop(&mut self) {
        self.core.shared.closed.store(true, Ordering::SeqCst);
    }
}

fn check(server: &Server, shared: &Arc<Shared>) {
    let shared = shared.clone();
    let sent = server.request_value("checkStatus", json!({}), move |answer| match answer {
        Ok(value) => shared.set(account::status(&value)),
        Err(error) => ide_core::diag::report(CHECKING, error),
    });
    if let Err(error) = sent {
        ide_core::diag::report(CHECKING, error);
    }
}

/// Asks for the account until the user signed in, the device code expired or the sign-in was cancelled.
fn poll(server: &Server, shared: &Shared, cancel: &Cancel) {
    let deadline = Instant::now() + Duration::from_secs(15 * 60);
    let mut told = false;
    while Instant::now() < deadline {
        let next = Instant::now() + POLL;
        while Instant::now() < next {
            if cancel.is_cancelled() || shared.closed.load(Ordering::SeqCst) {
                return;
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        let account = match ide_lsp::wait(|reply| server.request_value("checkStatus", json!({}), reply)) {
            Ok(value) => account::status(&value),
            Err(error) => {
                if !told {
                    ide_core::diag::report(CHECKING, error);
                }
                told = true;
                continue;
            }
        };
        let done = matches!(account, Account::SignedIn { .. } | Account::NoSubscription { .. });
        shared.set(account);
        if done {
            return;
        }
    }
}

/// What a failed request means for the user; `down` says whether the server stopped for good.
fn error_of(error: ide_lsp::Error, down: bool) -> Error {
    match error {
        ide_lsp::Error::Cancelled => Error::Cancelled,
        ide_lsp::Error::NotRunning | ide_lsp::Error::ServerGone if down => Error::Unavailable(texts::copilot_down()),
        ide_lsp::Error::NotRunning | ide_lsp::Error::ServerGone => Error::Unavailable(texts::copilot_starting()),
        ide_lsp::Error::Malformed(message) => Error::Malformed(message),
        ide_lsp::Error::Server { message, .. } => {
            let lower = message.to_ascii_lowercase();
            if ["not signed in", "notsignedin", "sign in", "not authenticated"]
                .iter()
                .any(|words| lower.contains(words))
            {
                Error::SignIn
            } else {
                Error::Unavailable(texts::failed("Copilot", &message))
            }
        }
        other => Error::Unavailable(texts::failed("Copilot", &other.to_string())),
    }
}

mod predict;

#[cfg(test)]
mod tests {
    use super::*;

    fn program(path: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        ide_core::testing::write(path, "#!/bin/sh\n");
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
    }

    #[test]
    fn the_installed_server_comes_before_one_on_the_path_and_only_programs_count() {
        let dir = ide_core::testing::scratch("predict-find");
        let (tools, plain, bin) = (dir.join("tools"), dir.join("plain"), dir.join("bin"));
        program(&plain.join(PROGRAM), 0o644);
        program(&bin.join(PROGRAM), 0o755);
        let path = vec![("PATH".to_string(), format!("::{}:{}", plain.display(), bin.display()))];
        assert_eq!(
            find(&tools, &path),
            Some(bin.join(PROGRAM)),
            "a file that cannot run is passed over"
        );
        assert_eq!(find(&tools, &[]), None);
        program(&tools.join("node_modules/.bin").join(PROGRAM), 0o755);
        assert_eq!(find(&tools, &path), Some(tools.join("node_modules/.bin").join(PROGRAM)));
        let own = tools.join(FOLDER).join("node_modules/.bin").join(PROGRAM);
        program(&own, 0o755);
        assert_eq!(find(&tools, &path), Some(own), "its own folder comes first");
    }

    #[test]
    fn only_the_packages_completions_do_not_use_are_removed() {
        let dir = ide_core::testing::scratch("predict-unused");
        let packages = dir.join("node_modules/@github");
        let names = [
            "copilot-darwin-arm64",
            "copilot-language-server",
            "copilot-language-server-darwin-arm64",
            "copilot-sdk-darwin-arm64",
            "keytar",
        ];
        for name in names {
            std::fs::create_dir_all(packages.join(name).join("inside")).unwrap();
        }
        let left = || {
            let mut left: Vec<_> = std::fs::read_dir(&packages)
                .unwrap()
                .map(|package| package.unwrap().file_name().into_string().unwrap())
                .collect();
            left.sort();
            left
        };
        remove_unused_packages(&dir, Some(NODE_MAJOR - 1));
        assert_eq!(
            left(),
            [names[1], names[2], names[4]],
            "an older node needs the native program"
        );
        remove_unused_packages(&dir, Some(NODE_MAJOR));
        assert_eq!(left(), [names[1], names[4]]);
    }

    #[test]
    fn a_failed_request_tells_the_user_whether_to_wait_sign_in_or_restart() {
        let server = |message: &str| ide_lsp::Error::Server {
            code: 1000,
            message: message.into(),
        };
        assert_eq!(error_of(ide_lsp::Error::Cancelled, false), Error::Cancelled);
        assert_eq!(
            error_of(ide_lsp::Error::NotRunning, false),
            Error::Unavailable(texts::copilot_starting())
        );
        assert_eq!(
            error_of(ide_lsp::Error::ServerGone, true),
            Error::Unavailable(texts::copilot_down())
        );
        assert_eq!(
            error_of(ide_lsp::Error::Malformed("no items".into()), false),
            Error::Malformed("no items".into())
        );
        for words in [
            "Not signed in",
            "NotSignedIn",
            "Please sign in",
            "User not authenticated",
        ] {
            assert_eq!(error_of(server(words), false), Error::SignIn, "{words}");
        }
        assert_eq!(
            error_of(server("rate limited"), false),
            Error::Unavailable(texts::failed("Copilot", "rate limited"))
        );
        assert_eq!(
            error_of(ide_lsp::Error::Timeout, false),
            Error::Unavailable(texts::failed("Copilot", &ide_lsp::Error::Timeout.to_string()))
        );
    }
}
