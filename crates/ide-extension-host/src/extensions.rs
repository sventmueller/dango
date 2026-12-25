//! The extensions at work: each is started when it is first asked something, and asked one thing after the other.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use ide_core::{Cancel, LockIgnoringPoison};
use ide_extension_wire::{
    ApiVersion, Call, Completion, CompletionLabel, Done, Failure, LabelPart, Operation, Worktree, limits,
};
use ide_extensions::{ExtensionId, Package};
use ide_net::Net;
use ide_net::node::Resolver;
use ide_process::Supervisor;
use serde_json::Value;

use crate::app::{Access, App};
use crate::calls::{Caller, Tools};
use crate::error::{Error, ServiceError};
use crate::folder::Folder;
use crate::link::{Bounds, Link};
use crate::programs::environment;
use crate::rights::{Decision, Right, Rights};
use crate::service::Service;
use crate::starter::Starter;

/// What the extensions of an app work with.
pub struct Setup {
    pub starter: Box<dyn Starter>,
    pub app: Arc<dyn App>,
    pub net: Box<dyn Net>,
    pub supervisor: Supervisor,
    /// The folder for the extensions' own files, outside the store with the packages.
    pub folder: PathBuf,
    /// The file with the user's rights, outside both.
    pub rights: PathBuf,
    /// The app's tools folder, where its own Node.js lies.
    pub tools: PathBuf,
}

/// The program a language server is started with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerStart {
    pub program: PathBuf,
    pub args: Vec<String>,
    /// The whole environment; a later entry of a name wins.
    pub env: Vec<(String, String)>,
}

/// Runs the code of extensions (E548, E549, E551). All of it belongs on a worker thread: asking an extension waits for
/// it, up to the user's answer to a question, and an answer is written to the disk. Clones share the same extensions.
#[derive(Clone)]
pub struct Extensions(Arc<Inner>);

struct Inner {
    service: Service,
    tools: Tools,
    running: Mutex<HashMap<ExtensionId, Arc<Running>>>,
    next: AtomicU64,
    /// Held while code is compiled, one piece after the other.
    compiling: Mutex<()>,
}

/// One version of an extension at work.
struct Running {
    number: u64,
    package: Package,
    folder: Folder,
    cancel: Cancel,
    /// The run of the service its code is loaded in; held while it is asked something.
    loaded: Mutex<Option<u64>>,
}

impl Extensions {
    pub fn new(setup: Setup) -> io::Result<Extensions> {
        Extensions::bounded(setup, Bounds::default())
    }

    pub(crate) fn bounded(setup: Setup, bounds: Bounds) -> io::Result<Extensions> {
        let asked = setup.app.clone();
        let rights = Rights::open(setup.rights, Box::new(move |request| asked.ask(request)))?;
        Ok(Extensions(Arc::new(Inner {
            service: Service::new(setup.starter, bounds),
            tools: Tools {
                app: setup.app,
                net: setup.net,
                rights,
                node: Resolver::new(&setup.supervisor, setup.tools),
                supervisor: setup.supervisor,
                root: setup.folder,
            },
            running: Mutex::default(),
            next: AtomicU64::new(1),
            compiling: Mutex::default(),
        })))
    }

    pub(crate) fn service(&self) -> &Service {
        &self.0.service
    }

    /// Compiles the package's code and grammars, so that their first use is quick; done once at the installation. No
    /// code runs, so this needs no trust. The version of the interface the code was built for, if there is code.
    pub fn prepare(&self, package: &Package) -> Result<Option<ApiVersion>, Error> {
        let _one = self.0.compiling.lock_ignoring_poison();
        let compile = |call, file: PathBuf| {
            let code = read_code(&file)?;
            self.0.service.link()?.call(call, code, &mut |_, _| nothing())
        };
        let mut version = None;
        if let Some(file) = package.code_file()
            && let (Done::Loaded(built_for), _) = compile(Call::Prepare, file)?
        {
            version = Some(built_for);
        }
        for name in package.manifest().grammars.keys() {
            if let Some(file) = package.grammar_file(name) {
                compile(Call::PrepareGrammar { name: name.clone() }, file)?;
            }
        }
        Ok(version)
    }

    /// How to start the package's language server `server` for `workspace`. The extension looks for it or loads it,
    /// and the user is asked for each right that takes.
    pub fn server(&self, package: &Package, server: &str, workspace: &Path) -> Result<ServerStart, Error> {
        let operation = Operation::Command { server: server.into() };
        let (running, done) = self.ask(package, server, workspace, &operation)?;
        let Done::Command(command) = done else {
            return Err(odd());
        };
        let failed = |why: String| Error::Program {
            program: command.program.clone(),
            why,
        };
        let caller = self.caller(&running, workspace);
        let login = self.0.tools.app.environment();
        let (program, right) = caller
            .programs(&login)
            .find(&command.program)
            .map_err(|why| failed(why.0))?;
        caller.need(right).map_err(|why| failed(why.0))?;
        let mut env = environment(&login);
        env.extend(command.env);
        Ok(ServerStart {
            program,
            args: command.args,
            env,
        })
    }

    /// The `initializationOptions` for `server`; none if the extension has none.
    pub fn initialization_options(
        &self,
        package: &Package,
        server: &str,
        workspace: &Path,
    ) -> Result<Option<Value>, Error> {
        let operation = Operation::InitializationOptions { server: server.into() };
        self.json(package, server, workspace, &operation)
    }

    /// The settings for `server`, from which its `workspace/configuration` is answered.
    pub fn workspace_configuration(
        &self,
        package: &Package,
        server: &str,
        workspace: &Path,
    ) -> Result<Option<Value>, Error> {
        let operation = Operation::WorkspaceConfiguration { server: server.into() };
        self.json(package, server, workspace, &operation)
    }

    /// What `server` of the package adds to the `initializationOptions` of another server, `target`, such as `vtsls`,
    /// which may be one of the app's own (E549).
    pub fn additional_initialization_options(
        &self,
        package: &Package,
        server: &str,
        target: &str,
        workspace: &Path,
    ) -> Result<Option<Value>, Error> {
        let operation = Operation::AdditionalInitializationOptions {
            server: server.into(),
            target: target.into(),
        };
        self.json(package, server, workspace, &operation)
    }

    /// What `server` of the package adds to the settings of another server, `target`.
    pub fn additional_workspace_configuration(
        &self,
        package: &Package,
        server: &str,
        target: &str,
        workspace: &Path,
    ) -> Result<Option<Value>, Error> {
        let operation = Operation::AdditionalWorkspaceConfiguration {
            server: server.into(),
            target: target.into(),
        };
        self.json(package, server, workspace, &operation)
    }

    /// How the completions of `server` are shown, one answer for each; none where the extension leaves it to the app.
    pub fn labels(
        &self,
        package: &Package,
        server: &str,
        workspace: &Path,
        completions: Vec<Completion>,
    ) -> Result<Vec<Option<CompletionLabel>>, Error> {
        let count = completions.len();
        let operation = Operation::Labels {
            server: server.into(),
            completions,
        };
        let (_, done) = self.ask(package, server, workspace, &operation)?;
        let Done::Labels(labels) = done else {
            return Err(odd());
        };
        let mut labels: Vec<_> = labels.into_iter().map(|label| label.filter(fits)).collect();
        labels.resize(count, None);
        Ok(labels)
    }

    /// What the user decided for the extension.
    pub fn rights(&self, extension: &ExtensionId) -> Vec<(Right, Decision)> {
        self.0.tools.rights.of(extension)
    }

    /// Keeps the user's answers to a [`Request`](crate::Request); the calls that waited go on. An error means that
    /// they hold only until the app ends.
    pub fn decide(&self, extension: &ExtensionId, answers: &[(Right, Decision)]) -> io::Result<()> {
        let rights = &self.0.tools.rights;
        let lost = answers.iter().any(|(right, decision)| {
            *decision == Decision::Refused && rights.decision(extension, right) == Some(Decision::Allowed)
        });
        let kept = rights.decide(extension, answers);
        if lost {
            self.end(extension);
        }
        kept
    }

    /// The user closed the question without an answer: what waits fails, and the next use asks again.
    pub fn dismiss(&self, extension: &ExtensionId) {
        self.0.tools.rights.dismiss(extension);
    }

    /// Withdraws `right`, or all of them without one, and ends what runs for the extension; the next use asks again.
    pub fn revoke(&self, extension: &ExtensionId, right: Option<&Right>) -> io::Result<()> {
        let kept = self.0.tools.rights.forget(extension, right);
        self.end(extension);
        kept
    }

    /// Forgets an extension that is being removed: its rights go, and the files it loaded with them.
    pub fn forget(&self, extension: &ExtensionId) -> io::Result<()> {
        self.revoke(extension, None)?;
        match std::fs::remove_dir_all(self.0.tools.work_folder(extension)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Ends the extension's code, its downloads and commands, and has the app end its language servers: after a right
    /// was withdrawn, and before the extension is switched off, updated or removed.
    pub fn end(&self, extension: &ExtensionId) {
        let running = self.0.running.lock_ignoring_poison().remove(extension);
        if let Some(running) = running {
            self.retire(&running);
        }
        self.0.tools.app.stop(extension);
    }

    /// Ends everything, as when the app quits.
    pub fn shut_down(&self) {
        let running = std::mem::take(&mut *self.0.running.lock_ignoring_poison());
        for one in running.values() {
            one.cancel.cancel();
        }
        self.0.service.stop();
    }

    /// Stops `running` and lets the service forget it.
    fn retire(&self, running: &Arc<Running>) {
        running.cancel.cancel();
        if let Some(link) = self.0.service.current() {
            let extension = running.number;
            ide_core::thread::detach_or_run("extension end", move || {
                // A run that ended meanwhile has forgotten it as well.
                let _gone = link.call(Call::Unload { extension }, Vec::new(), &mut |_, _| nothing());
            });
        }
    }

    fn caller<'a>(&'a self, running: &'a Running, workspace: &'a Path) -> Caller<'a> {
        Caller {
            tools: &self.0.tools,
            extension: &running.package.manifest().id,
            folder: &running.folder,
            workspace,
            cancel: &running.cancel,
        }
    }

    fn json(
        &self,
        package: &Package,
        server: &str,
        workspace: &Path,
        operation: &Operation,
    ) -> Result<Option<Value>, Error> {
        let (_, done) = self.ask(package, server, workspace, operation)?;
        let Done::Json(text) = done else {
            return Err(odd());
        };
        let read = |text: String| {
            serde_json::from_str(&text).map_err(|error| Error::Extension(Failure::Refused(format!("no JSON: {error}"))))
        };
        let value: Option<Value> = text.map(read).transpose()?;
        Ok(value.filter(|value| !value.is_null()))
    }

    /// Asks the extension, starting it first if it does not run.
    fn ask(
        &self,
        package: &Package,
        server: &str,
        workspace: &Path,
        operation: &Operation,
    ) -> Result<(Arc<Running>, Done), Error> {
        match self.0.tools.app.access(workspace) {
            Access::Trusted => {}
            Access::Untrusted => return Err(Error::Untrusted),
            Access::Remote => return Err(Error::Remote),
        }
        if !package.manifest().language_servers.contains_key(server) {
            return Err(Error::Missing(format!("language server {server}")));
        }
        let running = self.running(package)?;
        let mut loaded = running.loaded.lock_ignoring_poison();
        let mut again = true;
        loop {
            if running.cancel.is_cancelled() {
                return Err(Error::Stopped);
            }
            let outcome = self.ask_loaded(&running, &mut loaded, workspace, operation);
            match outcome {
                // The service had just ended for want of work.
                Err(Error::Stopped) if again => again = false,
                Err(error) => {
                    if gone(&error) {
                        *loaded = None;
                    }
                    return Err(error);
                }
                Ok(done) => {
                    drop(loaded);
                    return Ok((running, done));
                }
            }
        }
    }

    fn ask_loaded(
        &self,
        running: &Running,
        loaded: &mut Option<u64>,
        workspace: &Path,
        operation: &Operation,
    ) -> Result<Done, Error> {
        let link = self.0.service.link()?;
        let caller = self.caller(running, workspace);
        if *loaded != Some(link.run) {
            self.load(running, &link, &caller)?;
            *loaded = Some(link.run);
        }
        let run = Call::Run {
            extension: running.number,
            worktree: Worktree {
                id: worktree_id(workspace),
                root: workspace.to_string_lossy().into_owned(),
            },
            operation: operation.clone(),
        };
        let (done, _) = link.call(run, Vec::new(), &mut |wanted, body| caller.answer(wanted, body))?;
        Ok(done)
    }

    fn load(&self, running: &Running, link: &Link, caller: &Caller) -> Result<(), Error> {
        let file = running
            .package
            .code_file()
            .ok_or_else(|| Error::Missing("code".into()))?;
        let code = &running.package.manifest().code;
        let declared = code.as_ref().and_then(|code| code.interface.as_ref());
        let load = Call::Load {
            extension: running.number,
            declared: declared.and_then(|version| ApiVersion::parse(version.as_str())),
            work: running.folder.root().to_string_lossy().into_owned(),
        };
        link.call(load, read_code(&file)?, &mut |wanted, body| caller.answer(wanted, body))?;
        Ok(())
    }

    /// The extension at work, or a new one, which takes the place of another version.
    fn running(&self, package: &Package) -> Result<Arc<Running>, Error> {
        let id = &package.manifest().id;
        let mut all = self.0.running.lock_ignoring_poison();
        if let Some(running) = all.get(id).filter(|running| running.package.root() == package.root()) {
            return Ok(running.clone());
        }
        let folder = Folder::new(&self.0.tools.work_folder(id))?;
        let running = Arc::new(Running {
            number: self.0.next.fetch_add(1, Ordering::Relaxed),
            package: package.clone(),
            folder,
            cancel: Cancel::new(),
            loaded: Mutex::default(),
        });
        let old = all.insert(id.clone(), running.clone());
        drop(all);
        if let Some(old) = old {
            self.retire(&old);
        }
        Ok(running)
    }
}

/// Whether the extension has to be started anew after `error`.
fn gone(error: &Error) -> bool {
    matches!(
        error,
        Error::Service(ServiceError::Crashed | ServiceError::TooSlow | ServiceError::TooMuchMemory)
            | Error::Extension(Failure::Trapped(_) | Failure::TooSlow | Failure::Unknown)
    )
}

fn odd() -> Error {
    Error::Extension(Failure::Refused("another answer than was asked for".into()))
}

/// The answer to questions nobody may ask.
fn nothing() -> crate::link::Answered {
    let answer = ide_extension_wire::HostAnswer::Failed("nothing is answered here".into());
    (answer, Vec::new())
}

/// The bytes of a package's WebAssembly.
pub(crate) fn read_code(file: &Path) -> Result<Vec<u8>, Error> {
    if std::fs::metadata(file)?.len() > limits::BODY as u64 {
        return Err(Error::Extension(Failure::Broken("the file is too large".into())));
    }
    Ok(std::fs::read(file)?)
}

/// A number for the folder that stays the same while the app runs.
fn worktree_id(workspace: &Path) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    workspace.hash(&mut hasher);
    hasher.finish()
}

/// Whether the label's ranges lie in its text, between whole characters.
fn fits(label: &CompletionLabel) -> bool {
    let mut shown = String::new();
    for part in &label.parts {
        match part {
            LabelPart::Text(text, _) => shown.push_str(text),
            LabelPart::Code(start, end) => match label.code.get(*start as usize..*end as usize) {
                Some(text) => shown.push_str(text),
                None => return false,
            },
        }
    }
    shown.get(label.filter.0 as usize..label.filter.1 as usize).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_whose_ranges_do_not_fit_is_dropped() {
        let label = |code: &str, parts: Vec<LabelPart>, filter| CompletionLabel {
            code: code.into(),
            parts,
            filter,
        };
        let text = LabelPart::Text(": Int".into(), None);
        assert!(fits(&label("fun f()", vec![LabelPart::Code(4, 5), text], (0, 1))));
        for (start, end, filter) in [
            (4, 99, (0, 1)),
            (5, 4, (0, 0)),
            (1, 2, (0, 1)),
            (0, 2, (0, 9)),
            (0, 2, (1, 2)),
        ] {
            assert!(
                !fits(&label("ä", vec![LabelPart::Code(start, end)], filter)),
                "{start} {end}"
            );
        }
    }
}
