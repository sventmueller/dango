//! Node.js for the npm language servers and js-debug (E375): a compatible node on the login shell's PATH, else the
//! pinned release the app downloads into its tools folder after the user agreed, checked against the SHA-256 written
//! here. A new release is a code change with new digests; a remote workspace finds its node on the server (E213).

use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use ide_core::LockRepairing;
use ide_process::Supervisor;
use ide_process::tool::{self, Helper};

use crate::install::{InstallError, Progress, Step};
use crate::unpack::{self, Links};
use crate::{Cancel, Net};

/// The oldest major version of a node on the PATH that is used.
pub const MIN_MAJOR: u32 = 20;

/// The Node.js release the app downloads.
pub const VERSION: &str = "v26.15.0";

/// The SHA-256 of the release's macOS archives by processor, from the release's `SHASUMS256.txt`.
const DIGESTS: &[(&str, &str)] = &[
    (
        "arm64",
        "6de622de10ad1bd66a25d6d5d9cef09aafc9b9985a79e83dfa0d52f0c93be406",
    ),
    (
        "x64",
        "4cb7bb2d4757f21159359588d340a77df31c6055af4948e0891de910474f7f06",
    ),
];

/// The largest archive that is downloaded.
const DOWNLOAD_LIMIT: u64 = 200 * 1024 * 1024;

const UNPACK_LIMITS: unpack::Limits = unpack::Limits {
    bytes: 1024 * 1024 * 1024,
    entries: 50_000,
};

/// How long `node --version` may take.
const VERSION_TIMEOUT: Duration = Duration::from_secs(20);

/// How often an installation waiting for another one looks again.
const TURN_POLL: Duration = Duration::from_millis(50);

/// Where the node that is used comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    /// The login shell's PATH.
    LoginShell,
    /// The app's tools folder, downloaded by the app.
    Downloaded,
}

/// The node to run, and npm beside it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub node: PathBuf,
    /// `None` when the login shell has node but no npm.
    pub npm: Option<PathBuf>,
    pub origin: Origin,
}

impl Node {
    /// `env` for the programs run with this node: the downloaded node's folder comes first on the PATH, so that
    /// scripts starting with `#!/usr/bin/env node` and npm's own find it.
    pub fn env(&self, env: &[(String, String)]) -> Vec<(String, String)> {
        let mut env = env.to_vec();
        if self.origin == Origin::Downloaded
            && let Some(bin) = self.node.parent()
        {
            let path = match tool::var(&env, "PATH") {
                Some(path) if !path.is_empty() => format!("{}:{path}", bin.display()),
                _ => bin.display().to_string(),
            };
            env.push(("PATH".into(), path));
        }
        env
    }
}

/// A release of Node.js for one processor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Release {
    pub(crate) version: String,
    /// Such as `arm64`.
    pub(crate) arch: String,
    pub(crate) url: String,
    pub(crate) sha256: String,
}

impl Release {
    /// The pinned release for `arch`, Node's name of the processor.
    pub(crate) fn pinned(arch: &str) -> Result<Release, InstallError> {
        let (_, sha256) = DIGESTS
            .iter()
            .find(|(name, _)| *name == arch)
            .ok_or_else(|| InstallError::Network(format!("Node.js {VERSION} has no download for {arch}")))?;
        Ok(Release {
            version: VERSION.into(),
            arch: arch.into(),
            url: format!("https://nodejs.org/dist/{VERSION}/node-{VERSION}-darwin-{arch}.tar.gz"),
            sha256: (*sha256).into(),
        })
    }

    /// The folder at the top of the archive.
    fn top(&self) -> String {
        format!("node-{}-darwin-{}", self.version, self.arch)
    }
}

/// Node's name of this Mac's processor.
fn this_arch() -> &'static str {
    match std::env::consts::ARCH {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    }
}

/// Where the pinned release lies in the tools folder `tools`.
pub fn folder(tools: &Path) -> PathBuf {
    tools.join(format!("node-{VERSION}"))
}

/// The major version of a node, if it printed one, for the modification time it had when asked.
type Seen = (Option<SystemTime>, u32);

/// Finds node for local work and installs the pinned release; remembers the version of each node it asked.
pub struct Resolver {
    supervisor: Supervisor,
    tools: PathBuf,
    /// The major version of a node by its path, for its modification time.
    majors: Mutex<HashMap<PathBuf, Seen>>,
    /// Held while the pinned release is installed, so that two tools that need it at once load it once.
    installing: Mutex<()>,
}

impl Resolver {
    /// A resolver for the app's tools folder `tools`.
    pub fn new(supervisor: &Supervisor, tools: PathBuf) -> Resolver {
        Resolver {
            supervisor: supervisor.clone(),
            tools,
            majors: Mutex::default(),
            installing: Mutex::default(),
        }
    }

    /// The node to use with the login shell's environment `env`: its own when at least [`MIN_MAJOR`], else the
    /// downloaded one. Runs `node --version` the first time it sees a node, so call it off the main thread.
    pub fn find(&self, env: &[(String, String)]) -> Option<Node> {
        let path = tool::var(env, "PATH");
        let login = tool::which("node", path).filter(|node| self.major(node, env).is_some_and(|m| m >= MIN_MAJOR));
        match login {
            Some(node) => Some(Node {
                node,
                npm: tool::which("npm", path),
                origin: Origin::LoginShell,
            }),
            None => self.downloaded(),
        }
    }

    /// `env` with the node [`find`](Self::find) picks, for programs that run with it.
    pub fn env(&self, env: &[(String, String)]) -> Vec<(String, String)> {
        match self.find(env) {
            Some(node) => node.env(env),
            None => env.to_vec(),
        }
    }

    /// The node found, or the pinned release downloaded and installed when there is none; only after the user agreed
    /// to the download. Blocks for a while, so call it off the main thread.
    pub fn find_or_install(
        &self,
        env: &[(String, String)],
        net: &dyn Net,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Node, InstallError> {
        if let Some(node) = self.find(env) {
            return Ok(node);
        }
        let _turn = self.turn(cancel)?;
        if let Some(node) = self.find(env) {
            return Ok(node);
        }
        self.install(&Release::pinned(this_arch())?, env, net, cancel, progress)
    }

    /// Waits until no other installation of the pinned release runs, or `cancel` ends the wait.
    fn turn(&self, cancel: &Cancel) -> Result<std::sync::MutexGuard<'_, ()>, InstallError> {
        loop {
            match self.installing.try_lock() {
                Ok(turn) => return Ok(turn),
                Err(std::sync::TryLockError::Poisoned(poisoned)) => return Ok(poisoned.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) if cancel.is_cancelled() => {
                    return Err(InstallError::Cancelled);
                }
                Err(std::sync::TryLockError::WouldBlock) => std::thread::sleep(TURN_POLL),
            }
        }
    }

    /// The major version of the node [`find`](Self::find) picks; off the main thread like that.
    pub fn major_found(&self, env: &[(String, String)]) -> Option<u32> {
        let node = self.find(env)?;
        self.major(&node.node, env)
    }

    fn downloaded(&self) -> Option<Node> {
        let bin = folder(&self.tools).join("bin");
        let node = bin.join("node");
        let npm = bin.join("npm");
        tool::is_executable(&node).then(|| Node {
            node,
            npm: npm.is_file().then_some(npm),
            origin: Origin::Downloaded,
        })
    }

    fn major(&self, node: &Path, env: &[(String, String)]) -> Option<u32> {
        let key = fs::canonicalize(node).unwrap_or_else(|_| node.to_path_buf());
        let stamp = fs::metadata(&key).and_then(|m| m.modified()).ok();
        if let Some((seen, major)) = self.majors.lock_or_reset("node versions").get(&key)
            && *seen == stamp
        {
            return Some(*major);
        }
        // No answer may only mean a busy Mac, so it is asked for again the next time.
        let major = self.version(node, env).as_deref().and_then(major_of)?;
        self.majors.lock_or_reset("node versions").insert(key, (stamp, major));
        Some(major)
    }

    /// What `node --version` prints.
    fn version(&self, node: &Path, env: &[(String, String)]) -> Option<String> {
        let helper = Helper {
            supervisor: &self.supervisor,
            env,
            timeout: VERSION_TIMEOUT,
            cancel: None,
        };
        let output = helper.run(node, &["--version"], Path::new("/"), &mut |_| {}).ok()?;
        output.succeeded().then(|| output.stdout.trim().to_string())
    }

    /// Downloads `release`, checks it, unpacks it into a scratch folder of this attempt alone and moves that into
    /// place, putting a previous install back when the move fails.
    pub(crate) fn install(
        &self,
        release: &Release,
        env: &[(String, String)],
        net: &dyn Net,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Node, InstallError> {
        fs::create_dir_all(&self.tools)?;
        let scratch = Scratch(own_folder(&self.tools)?);
        let archive = scratch.0.join("node.tar.gz");
        progress(Progress::Step(Step::Downloading));
        let actual = crate::download(
            net,
            &release.url,
            &archive,
            cancel,
            Some(DOWNLOAD_LIMIT),
            &mut |done, total| {
                progress(Progress::Bytes { done, total });
            },
        )?;
        progress(Progress::Step(Step::Verifying));
        if actual != release.sha256 {
            return Err(InstallError::Checksum {
                expected: release.sha256.clone(),
                actual,
            });
        }
        progress(Progress::Step(Step::Unpacking));
        let unpacked = scratch.0.join("node");
        fs::create_dir(&unpacked)?;
        let mut gz = flate2::read::GzDecoder::new(File::open(&archive)?);
        unpack::unpack(
            &mut gz,
            &unpacked,
            Some(&release.top()),
            Links::Make,
            UNPACK_LIMITS,
            cancel,
        )?;
        self.check_runs(&unpacked.join("bin/node"), &release.version, env)?;
        let target = folder(&self.tools);
        swap_in(&unpacked, &target, &scratch.0.join("previous"))?;
        progress(Progress::Step(Step::Done));
        self.downloaded()
            .ok_or_else(|| InstallError::Unusable(format!("{} has no bin/node", target.display())))
    }

    fn check_runs(&self, node: &Path, version: &str, env: &[(String, String)]) -> Result<(), InstallError> {
        let helper = Helper {
            supervisor: &self.supervisor,
            env,
            timeout: VERSION_TIMEOUT,
            cancel: None,
        };
        let output = helper
            .run(node, &["--version"], Path::new("/"), &mut |_| {})
            .map_err(|error| InstallError::Unusable(error.to_string()))?;
        let printed = output.stdout.trim();
        if output.succeeded() && printed == version {
            Ok(())
        } else {
            Err(InstallError::Unusable(format!(
                "node --version printed {printed:?}, not {version}"
            )))
        }
    }
}

/// The major version in what `node --version` prints, such as 22 for `v22.11.0`.
fn major_of(version: &str) -> Option<u32> {
    version.trim().strip_prefix('v')?.split('.').next()?.parse().ok()
}

/// A new folder in `tools` that no other installation uses, in this process or another.
fn own_folder(tools: &Path) -> std::io::Result<PathBuf> {
    let id = std::process::id();
    let mut n = 0u32;
    loop {
        let path = tools.join(format!(".node-{id}-{n}"));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
            Err(error) => return Err(error),
        }
    }
}

/// Moves `new` to `target`, first moving what is there to `aside`, and moves that back when `new` cannot follow; the
/// error names both failures where that fails too.
fn swap_in(new: &Path, target: &Path, aside: &Path) -> std::io::Result<()> {
    let moved = match fs::rename(target, aside) {
        Ok(()) => true,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => false,
        Err(error) => return Err(error),
    };
    if let Err(error) = fs::rename(new, target) {
        if moved && let Err(back) = fs::rename(aside, target) {
            let both = format!("{error}; the earlier installation could not be put back: {back}");
            return Err(std::io::Error::new(error.kind(), both));
        }
        return Err(error);
    }
    Ok(())
}

/// A folder that exists only during an installation; removed when it ends, whichever way.
struct Scratch(PathBuf);

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(test)]
mod tests;
