//! Installing the pinned tools of [`ide_tools`] into the app's tools folder (E555): in a folder of their own, checked
//! against their digests, started once and only then moved to where they are found. `archive` takes files of a release,
//! `node` what npm brings, `built` what the user's Go, Ruby or .NET builds, `rust_src` the standard library's source
//! for rust-analyzer on a remote workspace's copy.

mod archive;
mod built;
mod node;
mod rust_src;

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use ide_process::Supervisor;
use ide_process::tool::{Helper, RunError};
use ide_tools::{Origin, Pin, Tool};

use crate::installed::{self, Staging};
use crate::toolchain;
pub use ide_net::install::{InstallError, Progress, Step};
use ide_net::{Cancel, Net};

/// How long one command of an installation, such as `npm ci`, may take.
const COMMAND_TIMEOUT: Duration = Duration::from_secs(15 * 60);

/// How long an installed program may take to print its version.
const PROBE_TIMEOUT: Duration = Duration::from_secs(60);

/// The largest file that is downloaded.
const DOWNLOAD_LIMIT: u64 = 400 * 1024 * 1024;

/// What the app can install.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Install {
    /// A pinned tool.
    Tool(Tool),
    /// The source of the Rust standard library for the toolchain the login shell's `rustc` names, from
    /// static.rust-lang.org, which rust-analyzer needs on a remote workspace's copy (E213). It follows the user's
    /// toolchain, so it is checked against the digest published beside it instead of a pinned one.
    RustSrc,
}

/// vtsls, the TypeScript server for projects whose compiler does not speak the protocol.
pub const VTSLS: Install = Install::Tool(Tool::Vtsls);

/// Installs into the tools folder with the login shell's environment.
pub struct Installer {
    supervisor: Supervisor,
    env: Vec<(String, String)>,
    tools: PathBuf,
    net: Arc<dyn Net>,
    node: Arc<ide_net::node::Resolver>,
    /// Whether a missing Node.js is downloaded too (E375).
    load_node: bool,
    /// The licenses the user accepted, as [`Tool::consent`] names them.
    consents: Vec<String>,
    /// The project whose Ruby a gem is installed for.
    project: Option<PathBuf>,
}

/// What an installation hears and tells while it runs.
struct Run<'a> {
    cancel: &'a Cancel,
    progress: &'a mut dyn FnMut(Progress),
}

impl Run<'_> {
    fn step(&mut self, step: Step) {
        (self.progress)(Progress::Step(step));
    }
}

impl Installer {
    /// An installer for `tools`, using `env`, the login shell's environment, and `net` for downloads.
    pub fn new(supervisor: &Supervisor, env: Vec<(String, String)>, tools: PathBuf, net: Arc<dyn Net>) -> Installer {
        let node = Arc::new(ide_net::node::Resolver::new(supervisor, tools.clone()));
        Installer::with_node(supervisor, env, tools, net, node)
    }

    /// The same with the `node` others share, so that two installations at once load it once.
    pub(crate) fn with_node(
        supervisor: &Supervisor,
        env: Vec<(String, String)>,
        tools: PathBuf,
        net: Arc<dyn Net>,
        node: Arc<ide_net::node::Resolver>,
    ) -> Installer {
        Installer {
            supervisor: supervisor.clone(),
            env,
            node,
            tools,
            net,
            load_node: false,
            consents: Vec::new(),
            project: None,
        }
    }

    /// The installer, downloading the pinned Node.js into the tools folder when a tool needs it and the login shell has
    /// no compatible one.
    #[must_use]
    pub fn loading_node(mut self) -> Installer {
        self.load_node = true;
        self
    }

    /// The installer, with the licenses the user accepted, as [`Tool::consent`] names them; a tool whose license is not
    /// among them is not installed (E556).
    #[must_use]
    pub fn with_consents(mut self, consents: Vec<String>) -> Installer {
        self.consents = consents;
        self
    }

    /// The installer for the trusted project at `root`, whose Ruby a gem is installed for.
    #[must_use]
    pub fn for_project(mut self, root: PathBuf) -> Installer {
        self.project = Some(root);
        self
    }

    /// Installs `what` and returns the program's path; one that is there already is left alone. Blocks for minutes, so
    /// call it off the main thread.
    pub fn install(
        &self,
        what: Install,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<PathBuf, InstallError> {
        let path = match what {
            Install::Tool(tool) => self.tool(tool, tool.pin(), &mut Run { cancel, progress })?,
            Install::RustSrc => self.rust_src(cancel, progress)?,
        };
        progress(Progress::Step(Step::Done));
        Ok(path)
    }

    /// Installs `tool` as `pin` describes it, its own except in tests.
    fn tool(&self, tool: Tool, pin: &Pin, run: &mut Run) -> Result<PathBuf, InstallError> {
        if tool.consent().is_some_and(|consent| !self.consents.contains(&consent)) {
            return Err(InstallError::Unlicensed(pin.name));
        }
        if let Some(needed) = pin.needs {
            self.tool(needed, needed.pin(), run)?;
        }
        std::fs::create_dir_all(&self.tools)?;
        let toolchain = match pin.toolchain {
            Some(needed) => Some(
                self.toolchain(tool, run.cancel)
                    .ok_or(InstallError::Missing(needed.program))?,
            ),
            None => None,
        };
        let variant = toolchain.as_ref().and_then(|found| found.variant.as_deref());
        if let Some(program) = installed::pinned(&self.tools, tool, variant, None) {
            return Ok(program);
        }
        let staging = Staging::new(&self.tools, pin.id)?;
        let made = staging.dir("tool")?;
        let mut env = self.env.clone();
        match (&pin.origin, &toolchain) {
            (Origin::Archive { pack, .. }, _) => self.archive(pin, *pack, &staging, &made, run)?,
            (
                Origin::Npm {
                    manifest,
                    lock,
                    without_optional_from,
                    ..
                },
                _,
            ) => env = self.npm(manifest, lock, *without_optional_from, &made, run)?,
            (Origin::Source(file), _) => env = self.source(file, &staging, &made, run)?,
            (Origin::Go { module, sums }, Some(go)) => {
                self.go(&go.program, module, pin.version, sums, &made, run)?;
            }
            (Origin::Gems(gems), Some(ruby)) => env = self.gems(&ruby.program, gems, &staging, &made, run)?,
            (Origin::Nuget { package, sha256 }, Some(dotnet)) => {
                env = self.nuget(&dotnet.program, (package, pin.version, sha256), &staging, &made, run)?;
            }
            _ => return Err(InstallError::Unusable(format!("{} names no toolchain", pin.name))),
        }
        let program = installed::program_in(&made, tool, None)
            .ok_or_else(|| InstallError::Unusable(format!("the installation left no {}", pin.program)))?;
        self.check_runs(tool, &program, &env, run.cancel)?;
        installed::note_size(&made)?;
        if run.cancel.is_cancelled() {
            return Err(InstallError::Cancelled);
        }
        installed::activate(&made, &installed::folder(&self.tools, tool, variant), tool)?;
        installed::pinned(&self.tools, tool, variant, None)
            .ok_or_else(|| InstallError::Unusable(format!("the installation left no {}", pin.program)))
    }

    /// The toolchain `tool` needs, for the project if there is one.
    fn toolchain(&self, tool: Tool, cancel: &Cancel) -> Option<toolchain::Found> {
        let job = self.job(&self.env, PROBE_TIMEOUT, cancel);
        toolchain::find(&job, tool, self.project.as_deref().unwrap_or(&self.tools))
    }

    fn job<'a>(&'a self, env: &'a [(String, String)], timeout: Duration, cancel: &'a Cancel) -> Helper<'a> {
        Helper {
            supervisor: &self.supervisor,
            env,
            timeout,
            cancel: Some(cancel),
        }
    }

    /// Runs `program` with `args` in `dir`, passing on the lines it prints; what it printed to standard output.
    fn command(
        &self,
        env: &[(String, String)],
        program: &Path,
        args: &[&str],
        dir: &Path,
        run: &mut Run,
    ) -> Result<String, InstallError> {
        let name = program.display().to_string();
        let output = self
            .job(env, COMMAND_TIMEOUT, run.cancel)
            .run(program, args, dir, &mut |line| {
                (run.progress)(Progress::Output(line.to_string()));
            })
            .map_err(|error| match error {
                RunError::Cancelled => InstallError::Cancelled,
                RunError::Timeout => InstallError::Failed {
                    program: name.clone(),
                    ending: None,
                    output: String::new(),
                },
                RunError::Start(error) => InstallError::Io(error),
            })?;
        if output.succeeded() {
            return Ok(output.stdout);
        }
        // `dotnet` tells its errors on standard output.
        let said = if output.stderr.trim().is_empty() {
            output.stdout
        } else {
            output.stderr
        };
        Err(InstallError::Failed {
            program: name,
            ending: Some(output.ending),
            output: said,
        })
    }

    /// Downloads `url` into `path` and checks it against the SHA-256 `expected`, in lowercase hex.
    fn download_checked(&self, url: &str, expected: &str, path: &Path, run: &mut Run) -> Result<(), InstallError> {
        run.step(Step::Downloading);
        let actual = self.download(url, path, run.cancel, run.progress)?;
        run.step(Step::Verifying);
        if actual == expected {
            Ok(())
        } else {
            Err(InstallError::Checksum {
                expected: expected.to_string(),
                actual,
            })
        }
    }

    /// Downloads `url` into `path` and returns the SHA-256 of what arrived, in lowercase hex.
    fn download(
        &self,
        url: &str,
        path: &Path,
        cancel: &Cancel,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<String, InstallError> {
        let bytes = &mut |done, total| progress(Progress::Bytes { done, total });
        Ok(ide_net::download(
            &*self.net,
            url,
            path,
            cancel,
            Some(DOWNLOAD_LIMIT),
            bytes,
        )?)
    }

    /// Starts `program` once to print its version, where the pin says how.
    fn check_runs(
        &self,
        tool: Tool,
        program: &Path,
        env: &[(String, String)],
        cancel: &Cancel,
    ) -> Result<(), InstallError> {
        let probe = tool.pin().probe;
        if probe.is_empty() {
            return Ok(());
        }
        let dir = program.parent().unwrap_or(&self.tools);
        match self
            .job(env, PROBE_TIMEOUT, cancel)
            .run(program, probe, dir, &mut |_| {})
        {
            Ok(output) if output.succeeded() => Ok(()),
            Ok(output) => Err(InstallError::Unusable(output.stderr)),
            Err(RunError::Cancelled) => Err(InstallError::Cancelled),
            Err(error) => Err(InstallError::Unusable(error.to_string())),
        }
    }
}

#[cfg(test)]
mod tests;
