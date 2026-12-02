//! What the self-test stands in for the agents on the Mac, the registry and the network, so that no self-test starts
//! an installed agent or reaches the network; process-wide, since agents are looked up on other threads.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use ide_core::LockIgnoringPoison;

/// The program the self-test starts as `claude`.
pub(crate) static TEST_PROGRAM: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Starts every Claude tab with `program` instead of the `claude` on the Mac, as the self-test runs a stand-in.
pub fn set_test_program(program: PathBuf) {
    *TEST_PROGRAM.lock_ignoring_poison() = Some(program);
}

/// Whether `program` is the self-test's stand-in for `claude`, which lives in the self-test's home and so may lie in
/// the folder an agent is looked for from.
pub(crate) fn is_test_program(program: &Path) -> bool {
    TEST_PROGRAM.lock_ignoring_poison().as_deref() == Some(program)
}

/// The launch every ACP tab gets in the self-test.
pub(crate) static TEST_LAUNCH: Mutex<Option<Option<ide_acp::Launch>>> = Mutex::new(None);

/// Starts every ACP tab with `launch`, as the self-test runs its test agent; with `None` no agent is found at all,
/// so the self-test never starts an agent installed on the Mac.
pub fn set_test_launch(launch: Option<ide_acp::Launch>) {
    *TEST_LAUNCH.lock_ignoring_poison() = Some(launch);
}

/// The app-server every Codex tab starts in the self-test, without its folder. Unset, the Codex choice takes the ACP
/// adapter, so no Codex on the Mac ever starts.
static TEST_CODEX: Mutex<Option<ide_codex::Launch>> = Mutex::new(None);

/// Starts every Codex tab's app-server with `launch`, as the self-test runs its stand-in.
pub fn set_test_codex(launch: Option<ide_codex::Launch>) {
    *TEST_CODEX.lock_ignoring_poison() = launch;
}

pub(crate) fn test_codex(cwd: &Path) -> Option<ide_codex::Launch> {
    TEST_CODEX.lock_ignoring_poison().clone().map(|mut launch| {
        launch.cwd = cwd.to_path_buf();
        launch
    })
}

/// The server every OpenCode tab starts in the self-test, without its folder. Unset, the OpenCode choice takes
/// `opencode acp`, so no OpenCode on the Mac ever starts.
static TEST_OPENCODE: Mutex<Option<ide_opencode::Launch>> = Mutex::new(None);

/// Starts every OpenCode tab's server with `launch`, as the self-test runs its stand-in.
pub fn set_test_opencode(launch: Option<ide_opencode::Launch>) {
    *TEST_OPENCODE.lock_ignoring_poison() = launch;
}

pub(crate) fn test_opencode(cwd: &Path) -> Option<ide_opencode::Launch> {
    TEST_OPENCODE.lock_ignoring_poison().clone().map(|mut launch| {
        launch.cwd = cwd.to_path_buf();
        launch
    })
}

/// The registry the self-test stands in for the one fetched from the network.
static TEST_REGISTER: Mutex<Option<ide_acp::Register>> = Mutex::new(None);
/// The folder of the agents the self-test installs, never the app's own.
static TEST_INSTALLS: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The files the self-test's stand-in network serves, by address; any other address fails.
static TEST_FILES: Mutex<Vec<(String, Vec<u8>)>> = Mutex::new(Vec::new());

/// Has the registry read as `register`, as if the user had fetched it.
pub fn set_test_register(register: ide_acp::Register) {
    *TEST_REGISTER.lock_ignoring_poison() = Some(register);
}

/// Has the app install agents into `root` and serve `files` instead of the network, which no self-test reaches.
pub fn set_test_installs(root: PathBuf, files: Vec<(String, Vec<u8>)>) {
    *TEST_INSTALLS.lock_ignoring_poison() = Some(root);
    *TEST_FILES.lock_ignoring_poison() = files;
}

pub(crate) fn test_register() -> Option<ide_acp::Register> {
    TEST_REGISTER.lock_ignoring_poison().clone()
}

pub(crate) fn test_installs() -> Option<PathBuf> {
    TEST_INSTALLS.lock_ignoring_poison().clone()
}

/// The stand-in network: the files `set_test_installs` gave, nothing else.
struct TestNet;

impl ide_net::Net for TestNet {
    fn get(&self, url: &str, accept: &str) -> std::io::Result<ide_net::Download> {
        let files = TEST_FILES.lock_ignoring_poison();
        match files.iter().find(|(own, _)| own == url) {
            Some((_, bytes)) => Ok(ide_net::Download {
                length: Some(bytes.len() as u64),
                body: Box::new(std::io::Cursor::new(bytes.clone())),
            }),
            None => ide_net::Offline.get(url, accept),
        }
    }
}

pub(crate) fn test_net() -> std::sync::Arc<dyn ide_net::Net> {
    std::sync::Arc::new(TestNet)
}

/// A played recording of Claude in `thread`, as the self-test plays one into an AI tab, its lines spaced 40 ms
/// apart.
pub fn replay_path(thread: ide_thread::Thread) -> crate::AgentPath {
    let replay = ide_claude::replay::Replay::new(
        thread,
        std::time::SystemTime::now(),
        std::time::Duration::from_millis(40),
    );
    crate::AgentPath::Replay(Box::new(replay))
}
