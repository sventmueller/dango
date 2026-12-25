//! What extensions ask the app for, done on the thread that waits for the extension: each step first checks the folder's
//! trust and the user's rights.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use ide_core::Cancel;
use ide_extension_wire::{Archive, HostAnswer, HostCall};
use ide_extensions::ExtensionId;
use ide_net::Net;
use ide_net::node::{Node, Resolver};
use ide_process::complete::{Limits, Run};
use ide_process::{Ending, Kind, Supervisor};

use crate::app::{Access, App, SettingsQuery};
use crate::download;
use crate::error::Reason;
use crate::fetch::{Fetch, Wanted};
use crate::folder::{Folder, words};
use crate::link::Answered;
use crate::programs::{Programs, environment};
use crate::rights::{Right, Rights};
use crate::{github, npm};

/// How long a command of an extension may run.
const COMMAND: Duration = Duration::from_secs(5 * 60);

/// The most a command may print.
const PRINTED: usize = 16 * 1024 * 1024;

/// The host Node.js comes from.
const NODE_HOST: &str = "nodejs.org";

/// What the calls of all extensions work with.
pub(crate) struct Tools {
    pub(crate) app: Arc<dyn App>,
    pub(crate) net: Box<dyn Net>,
    pub(crate) rights: Rights,
    pub(crate) supervisor: Supervisor,
    pub(crate) node: Resolver,
    /// The folder with what extensions keep, one folder for each.
    pub(crate) root: PathBuf,
}

impl Tools {
    /// The folder `extension` keeps its files in.
    pub(crate) fn work_folder(&self, extension: &ExtensionId) -> PathBuf {
        self.root.join("work").join(extension.as_str())
    }
}

/// One extension at work for one project.
pub(crate) struct Caller<'a> {
    pub(crate) tools: &'a Tools,
    pub(crate) extension: &'a ExtensionId,
    pub(crate) folder: &'a Folder,
    pub(crate) workspace: &'a Path,
    pub(crate) cancel: &'a Cancel,
}

type Outcome = Result<HostAnswer, Reason>;

impl Caller<'_> {
    pub(crate) fn answer(&self, wanted: HostCall, body: Vec<u8>) -> Answered {
        let plain = |outcome: Outcome| {
            let answer = outcome.unwrap_or_else(|Reason(why)| HostAnswer::Failed(why));
            (answer, Vec::new())
        };
        if let HostCall::File(call) = wanted {
            return match self.folder.step(call, &body) {
                Ok((answer, bytes)) => (HostAnswer::File(Ok(answer)), bytes),
                Err(error) => (HostAnswer::File(Err(error)), Vec::new()),
            };
        }
        if self.cancel.is_cancelled() {
            return plain(Err("the extension was stopped".into()));
        }
        // The user may have withdrawn the trust since the call began.
        if self.tools.app.access(self.workspace) != Access::Trusted {
            return plain(Err("the folder is not trusted".into()));
        }
        let with_body = match wanted {
            HostCall::Run(command) => self.run(&command),
            HostCall::Fetch {
                method,
                url,
                headers,
                redirects,
            } => self
                .fetch(None)
                .whole(Wanted {
                    method,
                    url: &url,
                    headers,
                    body,
                    redirects,
                })
                .map(|(headers, body)| (HostAnswer::Response { headers }, body)),
            HostCall::ReadProject { path } => self.read_project(&path).map(|bytes| (HostAnswer::Bytes, bytes)),
            other => return plain(self.small(other)),
        };
        with_body.unwrap_or_else(|why| plain(Err(why)))
    }

    /// The calls whose answer has no bytes beside it.
    fn small(&self, wanted: HostCall) -> Outcome {
        match wanted {
            HostCall::Settings { category, key, place } => {
                let query = SettingsQuery {
                    category,
                    key,
                    path: place.map(|place| place.path).unwrap_or_default(),
                };
                let settings = self.tools.app.settings(self.workspace, &query);
                Ok(HostAnswer::Text(if settings.is_null() {
                    query.default().to_string()
                } else {
                    settings.to_string()
                }))
            }
            HostCall::Download { url, path, archive } => self.download(&url, &path, archive),
            HostCall::MakeExecutable { path } => match self.folder.make_executable(&path) {
                Ok(()) => Ok(HostAnswer::Done),
                Err(error) => Err(words(error).into()),
            },
            HostCall::Status { server, status } => {
                self.tools.app.status(self.extension, &server, &status);
                Ok(HostAnswer::Done)
            }
            HostCall::LatestRelease {
                repository,
                require_assets,
                pre_release,
            } => github::latest(&self.fetch(None), &repository, require_assets, pre_release).map(HostAnswer::Release),
            HostCall::ReleaseByTag { repository, tag } => {
                github::by_tag(&self.fetch(None), &repository, &tag).map(HostAnswer::Release)
            }
            HostCall::Node => {
                self.need(Right::Program("node".into()))?;
                let node = self.node(&self.tools.app.environment())?;
                Ok(HostAnswer::Text(node.node.to_string_lossy().into_owned()))
            }
            HostCall::NpmLatest { package } => {
                self.need(Right::Npm(npm::checked(&package)?.to_string()))?;
                npm::latest(&self.fetch(Some(npm::REGISTRY)), &package).map(HostAnswer::Text)
            }
            HostCall::NpmInstalled { package } => npm::installed(self.folder, &package).map(HostAnswer::Maybe),
            HostCall::NpmInstall { package, version } => self.npm_install(&package, &version),
            HostCall::Which { name } => Ok(HostAnswer::Maybe(self.which(&name))),
            HostCall::Environment => Ok(HostAnswer::Environment(environment(&self.tools.app.environment()))),
            HostCall::File(_) | HostCall::Run(_) | HostCall::Fetch { .. } | HostCall::ReadProject { .. } => {
                Err("that is not answered here".into())
            }
        }
    }

    pub(crate) fn need(&self, right: Right) -> Result<(), Reason> {
        self.tools
            .rights
            .need(self.extension, right, self.cancel)
            .map_err(Reason::of)
    }

    fn fetch<'a>(&'a self, covered: Option<&'a str>) -> Fetch<'a> {
        Fetch {
            net: self.tools.net.as_ref(),
            rights: &self.tools.rights,
            extension: self.extension,
            cancel: self.cancel,
            covered,
        }
    }

    /// The app's own folder for files that are not in place yet.
    fn staging(&self, purpose: &str) -> PathBuf {
        self.tools.root.join(purpose).join(self.extension.as_str())
    }

    fn download(&self, url: &str, path: &str, archive: Archive) -> Outcome {
        let staging = self.staging("downloads");
        download::download(&self.fetch(None), &staging, self.folder, url, path, archive)?;
        Ok(HostAnswer::Done)
    }

    /// The node on the PATH, or the app's own, which is loaded if it is not there yet.
    fn node(&self, env: &[(String, String)]) -> Result<Node, Reason> {
        if let Some(node) = self.tools.node.find(env) {
            return Ok(node);
        }
        self.need(Right::Host(NODE_HOST.into()))?;
        let found = self
            .tools
            .node
            .find_or_install(env, &self.fetch(None), self.cancel, &mut |_| {});
        found.map_err(Reason::of)
    }

    fn npm_install(&self, package: &str, version: &str) -> Outcome {
        self.need(Right::Npm(npm::checked(package)?.to_string()))?;
        let env = environment(&self.tools.app.environment());
        let node = self.node(&env)?;
        npm::install(
            self.cancel,
            &self.tools.supervisor,
            &node,
            &env,
            &self.staging("npm"),
            self.folder,
            (package, version),
        )?;
        Ok(HostAnswer::Done)
    }

    /// The program called `name`, if it is there and the user allows it; a missing one is no question.
    fn which(&self, name: &str) -> Option<String> {
        let env = self.tools.app.environment();
        let (path, right) = self.programs(&env).which(name)?;
        self.need(right).ok()?;
        path.into_os_string().into_string().ok()
    }

    pub(crate) fn programs<'a>(&'a self, env: &'a [(String, String)]) -> Programs<'a> {
        Programs {
            folder: self.folder,
            workspace: self.workspace,
            env,
        }
    }

    fn run(&self, wanted: &ide_extension_wire::Command) -> Result<Answered, Reason> {
        let env = environment(&self.tools.app.environment());
        let (program, right) = self.programs(&env).find(&wanted.program)?;
        self.need(right)?;
        let mut command = Command::new(&program);
        command
            .args(&wanted.args)
            .current_dir(self.folder.root())
            .env_clear()
            .envs(env)
            .envs(wanted.env.iter().map(|(name, value)| (name, value)));
        let run = Run {
            supervisor: &self.tools.supervisor,
            limits: Limits {
                stdout: PRINTED,
                ..Limits::new(COMMAND)
            },
            cancel: Some(self.cancel),
        };
        let finished = run
            .command(command, Kind::Tool, wanted.program.clone(), None)
            .map_err(Reason::of)?;
        let output = u32::try_from(finished.stdout.len()).map_err(Reason::of)?;
        let mut bytes = finished.stdout;
        bytes.extend(finished.stderr.text.into_bytes());
        let status = match finished.ending {
            Ending::Code(code) => Some(code),
            _ => None,
        };
        Ok((HostAnswer::Ran { status, output }, bytes))
    }

    fn read_project(&self, path: &str) -> Result<Vec<u8>, Reason> {
        let project = Folder::existing(self.workspace)?;
        Ok(project.read_file(path).map_err(words)?)
    }
}

#[cfg(test)]
mod tests;
