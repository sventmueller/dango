//! The user's Rust toolchain and the source of its standard library, which rust-analyzer needs on a remote workspace's
//! copy (E213).

use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::tool::{self, Helper};

/// How long a helper such as `rustup which` may take.
const HELPER_TIMEOUT: Duration = Duration::from_secs(20);

/// The Rust toolchain of the login shell, as `rustc` names it in a neutral folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Toolchain {
    pub(crate) sysroot: PathBuf,
    pub(crate) rustc: PathBuf,
    pub(crate) cargo: PathBuf,
    /// Such as `1.100.1`, or `1.101.0-nightly`.
    pub(crate) release: String,
}

impl Toolchain {
    /// The source of the standard library: the toolchain's own `rust-src`, else the one the app installed for its
    /// release.
    pub(crate) fn src(&self, tools: &Path) -> Option<PathBuf> {
        [
            self.sysroot.join("lib/rustlib/src/rust/library"),
            rust_src(tools, &self.release),
        ]
        .into_iter()
        .find(|dir| dir.is_dir())
    }

    /// Whether static.rust-lang.org has its `rust-src` by release number alone, as for a stable release.
    pub(crate) fn stable(&self) -> bool {
        !self.release.is_empty() && self.release.chars().all(|c| c.is_ascii_digit() || c == '.')
    }
}

/// Where the app keeps the standard library's source for the Rust `release` in the tools folder `tools`.
pub(crate) fn rust_src(tools: &Path, release: &str) -> PathBuf {
    tools
        .join("rust-src")
        .join(release)
        .join("rust-src/lib/rustlib/src/rust/library")
}

/// The toolchain `rustup`, or else the `rustc` on the PATH of `env`, names when asked in `neutral`, a folder no
/// project configures; every program of it by absolute path.
pub(crate) fn toolchain(supervisor: &Supervisor, env: &[(String, String)], neutral: &Path) -> Option<Toolchain> {
    let job = Helper {
        supervisor,
        env,
        timeout: HELPER_TIMEOUT,
        cancel: None,
    };
    let ask = |program: &Path, args: &[&str]| {
        job.run(program, args, neutral, &mut |_| {})
            .ok()
            .filter(tool::Output::succeeded)
            .map(|output| output.stdout)
    };
    let path = tool::var(env, "PATH");
    let home = tool::var(env, "HOME").map_or_else(ide_core::paths::home, PathBuf::from);
    let rustup = tool::which("rustup", path).or_else(|| {
        let candidate = home.join(".cargo/bin/rustup");
        tool::is_executable(&candidate).then_some(candidate)
    });
    let rustc = rustup
        .and_then(|rustup| ask(&rustup, &["which", "rustc"]))
        .map(|out| PathBuf::from(out.trim()))
        .filter(|rustc| tool::is_executable(rustc))
        .or_else(|| tool::which("rustc", path))?;
    let sysroot = PathBuf::from(ask(&rustc, &["--print", "sysroot"])?.trim());
    let release = ask(&rustc, &["-vV"])?
        .lines()
        .find_map(|line| line.strip_prefix("release: "))?
        .trim()
        .to_string();
    let own = |name: &str| Some(sysroot.join("bin").join(name)).filter(|p| tool::is_executable(p));
    Some(Toolchain {
        rustc: own("rustc").unwrap_or(rustc),
        cargo: own("cargo")?,
        sysroot,
        release,
    })
}
