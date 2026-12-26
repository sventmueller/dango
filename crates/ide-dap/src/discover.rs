//! Finding a debug adapter with the login shell's environment (E93): lldb-dap through `xcrun`, `dlv` on the PATH or
//! in Go's bin folder, js-debug in the app's tools folder, debugpy in the project's Python.
//!
//! Only for trusted folders: the project's Python and the adapters run code the project controls.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::diag::report;
use ide_process::Supervisor;

use crate::adapter::{Adapter, AdapterKind, free_port};
use crate::js_debug::{JS_DEBUG, js_debug_server};
use ide_process::tool::{self, Helper};

/// How long a helper such as `xcrun --find` or `go env` may take.
const HELPER_TIMEOUT: Duration = Duration::from_secs(20);

/// What is reported when a program a debug adapter is found through could not be asked.
const LOOKING: &str = "looking for a debug adapter";

/// What the app can install itself when an adapter is missing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Install {
    /// vscode-js-debug in its pinned version, checked against its digest, into the tools folder.
    JsDebug,
}

/// No adapter was found; what the status bar says about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Missing {
    pub(crate) kind: AdapterKind,
    /// The adapter's program as the user knows it, such as `dlv`.
    pub(crate) program: &'static str,
    /// A program it needs that the login shell's PATH lacks, such as `node`; install that first.
    pub needs: Option<&'static str>,
    /// What the app can install itself, after the user agreed.
    pub install: Option<Install>,
    /// The command the user installs it with, when the app cannot.
    pub(crate) command: Option<String>,
}

impl fmt::Display for Missing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} is not installed", self.program)?;
        if let Some(needs) = self.needs {
            write!(f, "; it needs {needs}")?;
        }
        if let Some(command) = &self.command {
            write!(f, "; install it with: {command}")?;
        }
        Ok(())
    }
}

/// Why there is no adapter to start.
#[derive(Debug)]
pub enum FindError {
    Missing(Missing),
    /// The Mac had no port for the adapter to listen on.
    Io(std::io::Error),
}

impl fmt::Display for FindError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FindError::Missing(missing) => missing.fmt(f),
            FindError::Io(error) => write!(f, "no port for the debug adapter: {error}"),
        }
    }
}

impl std::error::Error for FindError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FindError::Missing(_) => None,
            FindError::Io(error) => Some(error),
        }
    }
}

/// Finds and installs adapters with the login shell's environment, never the app's own.
pub struct Adapters {
    supervisor: Supervisor,
    env: Vec<(String, String)>,
    tools: PathBuf,
    /// The node js-debug runs with: the login shell's, or the one the app downloaded.
    node: ide_net::node::Resolver,
}

impl Adapters {
    /// Adapters found with `env`, the login shell's environment, and the app's tools folder.
    pub fn new(supervisor: &Supervisor, env: Vec<(String, String)>) -> Adapters {
        Adapters::with_tools(supervisor, env, ide_core::paths::tools_dir())
    }

    /// Adapters with another tools folder, for tests.
    pub fn with_tools(supervisor: &Supervisor, env: Vec<(String, String)>, tools: PathBuf) -> Adapters {
        Adapters {
            supervisor: supervisor.clone(),
            env,
            node: ide_net::node::Resolver::new(supervisor, tools.clone()),
            tools,
        }
    }

    /// The login shell's environment the adapters get.
    pub(crate) fn env(&self) -> &[(String, String)] {
        &self.env
    }

    pub fn supervisor(&self) -> &Supervisor {
        &self.supervisor
    }

    pub(crate) fn tools(&self) -> &Path {
        &self.tools
    }

    /// The adapter of `kind` for the project at `root`, ready to start; blocks while helpers run, so call it off
    /// the main thread. The caller has decided that `root` is trusted.
    pub fn find(&self, kind: AdapterKind, root: &Path) -> Result<Adapter, FindError> {
        match kind {
            AdapterKind::Lldb => self.lldb(root),
            AdapterKind::Go => self.delve(root),
            AdapterKind::JsDebug => self.js_debug(root),
            AdapterKind::Python => self.debugpy(root),
            #[cfg(any(test, feature = "testing"))]
            AdapterKind::Fake => Ok(Adapter::fake(crate::fake::Script::default())),
        }
    }

    /// The node js-debug runs with on this Mac: the login shell's when it is compatible, else the pinned Node.js,
    /// downloaded into the tools folder; only after the user agreed to that download. Blocks for a while, so call it
    /// off the main thread.
    pub fn install_node(
        &self,
        net: &dyn ide_net::Net,
        cancel: &ide_net::Cancel,
        progress: &mut dyn FnMut(ide_net::install::Progress),
    ) -> Result<PathBuf, ide_net::install::InstallError> {
        Ok(self.node.find_or_install(&self.env, net, cancel, progress)?.node)
    }

    pub(crate) fn helper(&self) -> Helper<'_> {
        Helper {
            supervisor: &self.supervisor,
            env: &self.env,
            timeout: HELPER_TIMEOUT,
            cancel: None,
        }
    }

    pub(crate) fn path(&self) -> Option<&str> {
        tool::var(&self.env, "PATH")
    }

    fn home(&self) -> PathBuf {
        tool::var(&self.env, "HOME").map_or_else(ide_core::paths::home, PathBuf::from)
    }

    /// What `program` answers to `args` in `dir`, if it ends well; one that could not be asked is reported, so that an
    /// adapter called missing for that reason leaves a trace.
    fn asked(&self, program: &Path, args: &[&str], dir: &Path) -> Option<tool::Output> {
        self.helper()
            .run(program, args, dir, &mut |_| {})
            .inspect_err(|error| report(LOOKING, format_args!("{}: {error}", program.display())))
            .ok()
            .filter(tool::Output::succeeded)
    }

    /// lldb-dap of the selected developer tools; `/usr/bin` only holds stand-ins that offer to install them.
    fn lldb(&self, root: &Path) -> Result<Adapter, FindError> {
        let home = self.home();
        let found = self
            .asked(Path::new("/usr/bin/xcode-select"), &["-p"], &home)
            .and_then(|_| self.asked(Path::new("/usr/bin/xcrun"), &["--find", "lldb-dap"], &home))
            .map(|output| PathBuf::from(output.stdout.trim()))
            .filter(|program| !program.starts_with("/usr/bin") && tool::is_executable(program));
        match found {
            Some(program) => Ok(Adapter::command(
                AdapterKind::Lldb,
                &program,
                &[],
                self.env.clone(),
                root,
            )),
            None => Err(FindError::Missing(Missing {
                kind: AdapterKind::Lldb,
                program: "lldb-dap",
                needs: None,
                install: None,
                command: Some("xcode-select --install".into()),
            })),
        }
    }

    /// `dlv` on the PATH or in Go's bin folder, listening for the session on a port of its own.
    fn delve(&self, root: &Path) -> Result<Adapter, FindError> {
        let program = tool::which("dlv", self.path()).or_else(|| {
            let go = tool::which("go", self.path())?;
            let output = self.asked(&go, &["env", "GOPATH"], &self.home())?;
            let first = output.stdout.trim().split(':').next()?.to_string();
            let dlv = Path::new(&first).join("bin/dlv");
            tool::is_executable(&dlv).then_some(dlv)
        });
        let missing = || {
            FindError::Missing(Missing {
                kind: AdapterKind::Go,
                program: "dlv",
                needs: tool::which("go", self.path()).is_none().then_some("go"),
                install: None,
                command: Some("go install github.com/go-delve/delve/cmd/dlv@latest".into()),
            })
        };
        let program = program.ok_or_else(missing)?;
        let port = free_port().map_err(FindError::Io)?;
        let args = vec!["dap".to_string(), format!("--listen=127.0.0.1:{port}")];
        Ok(Adapter::listening(
            AdapterKind::Go,
            &program,
            &args,
            self.env.clone(),
            root,
            port,
        ))
    }

    /// js-debug's DAP server from the tools folder, run by Node, listening on a port of its own.
    fn js_debug(&self, root: &Path) -> Result<Adapter, FindError> {
        let node = self.node.find(&self.env);
        let server = js_debug_server(&self.tools);
        let missing = |needs| {
            FindError::Missing(Missing {
                kind: AdapterKind::JsDebug,
                program: "js-debug",
                needs,
                install: Some(Install::JsDebug),
                command: None,
            })
        };
        let Some(node) = node else {
            return Err(missing(Some("node")));
        };
        if !server.is_file() {
            return Err(missing(None));
        }
        let port = free_port().map_err(FindError::Io)?;
        let args = vec![server.display().to_string(), port.to_string(), "127.0.0.1".to_string()];
        let env = node.env(&self.env);
        let mut adapter = Adapter::listening(AdapterKind::JsDebug, &node.node, &args, env, root, port);
        adapter.label = format!("js-debug {}", JS_DEBUG.version);
        Ok(adapter)
    }

    /// debugpy's adapter in the project's Python.
    fn debugpy(&self, root: &Path) -> Result<Adapter, FindError> {
        let python = self.python(root);
        let Some(python) = python else {
            return Err(FindError::Missing(Missing {
                kind: AdapterKind::Python,
                program: "debugpy",
                needs: Some("python3"),
                install: None,
                command: None,
            }));
        };
        let has = self.asked(&python, &["-c", "import debugpy"], root);
        if has.is_none() {
            return Err(FindError::Missing(Missing {
                kind: AdapterKind::Python,
                program: "debugpy",
                needs: None,
                install: None,
                command: Some(self.debugpy_command(&python, root)),
            }));
        }
        let args = vec!["-m".to_string(), "debugpy.adapter".to_string()];
        Ok(Adapter::command(
            AdapterKind::Python,
            &python,
            &args,
            self.env.clone(),
            root,
        ))
    }

    /// How to install debugpy for `python`: with pip, or into a new virtual environment of the project when the
    /// interpreter refuses pip's packages (PEP 668), as Homebrew's does.
    fn debugpy_command(&self, python: &Path, root: &Path) -> String {
        if self.asked(python, &["-c", EXTERNALLY_MANAGED], root).is_none() {
            return format!("{} -m pip install debugpy", quoted(python));
        }
        let venv = root.join(".venv");
        format!(
            "{} -m venv {} && {} -m pip install debugpy",
            quoted(python),
            quoted(&venv),
            quoted(&venv.join("bin/python"))
        )
    }

    /// The project's Python: its virtual environment, the one the login shell activated, or `python3` on the PATH.
    pub(crate) fn python(&self, root: &Path) -> Option<PathBuf> {
        let venvs = [".venv", "venv", "env"].map(|name| root.join(name).join("bin/python"));
        let active = tool::var(&self.env, "VIRTUAL_ENV").map(|v| Path::new(v).join("bin/python"));
        venvs
            .into_iter()
            .chain(active)
            .find(|p| tool::is_executable(p))
            .or_else(|| tool::which("python3", self.path()))
            .filter(|p| !is_stub(p) || self.has_developer_tools())
    }

    fn has_developer_tools(&self) -> bool {
        self.asked(Path::new("/usr/bin/xcode-select"), &["-p"], &self.home())
            .is_some()
    }
}

/// Exits with 0 where pip refuses to install into the interpreter; a virtual environment never refuses.
const EXTERNALLY_MANAGED: &str = "import os, sys, sysconfig; sys.exit(sys.prefix != sys.base_prefix or not os.path.isfile(os.path.join(sysconfig.get_path('stdlib'), 'EXTERNALLY-MANAGED')))";

/// `path` as one word of a shell command.
fn quoted(path: &Path) -> String {
    let text = path.display().to_string();
    if text.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        text
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

/// `/usr/bin/python3` only stands in for the developer tools and asks to install them when they are missing.
fn is_stub(program: &Path) -> bool {
    program.starts_with("/usr/bin")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tools(files: &[&str]) -> ide_core::testing::Scratch {
        let dir = ide_core::testing::scratch("dap-tools");
        for file in files {
            let path = dir.join(file);
            let body = if path.ends_with("node") {
                "#!/bin/sh\necho v22.0.0\n"
            } else {
                "#!/bin/sh\n"
            };
            ide_core::testing::executable(&path, body);
        }
        dir
    }

    fn lacks(found: Result<Adapter, FindError>) -> Missing {
        match found {
            Err(FindError::Missing(missing)) => missing,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn js_debug_needs_node_and_is_offered_for_installation() {
        let empty = tools(&[]);
        let adapters = Adapters::with_tools(
            &Supervisor::new(),
            vec![("PATH".into(), String::new())],
            empty.to_path_buf(),
        );
        let missing = lacks(adapters.find(AdapterKind::JsDebug, &empty));
        assert_eq!((missing.needs, missing.install), (Some("node"), Some(Install::JsDebug)));
        let with_node = tools(&["bin/node"]);
        let path = with_node.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], with_node.to_path_buf());
        let missing = lacks(adapters.find(AdapterKind::JsDebug, &with_node));
        assert_eq!((missing.needs, missing.install), (None, Some(Install::JsDebug)));
        let old = tools(&[]);
        crate::stub_tests::script(&old.join("bin/node"), "echo v18.20.4");
        let path = old.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], old.to_path_buf());
        let missing = lacks(adapters.find(AdapterKind::JsDebug, &old));
        assert_eq!(missing.needs, Some("node"), "Node.js before 20 does not count");
    }

    #[test]
    fn dlv_on_the_path_listens_on_a_port_and_a_missing_one_names_its_install_command() {
        let dir = tools(&["bin/dlv", "bin/go"]);
        let path = dir.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], dir.to_path_buf());
        let adapter = adapters.find(AdapterKind::Go, &dir).unwrap();
        assert_eq!(adapter.program(), Some(dir.join("bin/dlv").as_path()));
        assert!(adapter.args()[1].starts_with("--listen=127.0.0.1:"));
        let none = Adapters::with_tools(
            &Supervisor::new(),
            vec![("PATH".into(), String::new())],
            dir.to_path_buf(),
        );
        let missing = lacks(none.find(AdapterKind::Go, &dir));
        assert_eq!(missing.needs, Some("go"));
        assert!(missing.command.unwrap().contains("go-delve/delve/cmd/dlv"));
    }

    #[test]
    fn the_projects_virtual_environment_comes_before_the_path() {
        let dir = tools(&[".venv/bin/python", "bin/python3"]);
        let path = dir.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], dir.to_path_buf());
        assert_eq!(adapters.python(&dir), Some(dir.join(".venv/bin/python")));
    }

    #[test]
    fn the_activated_environment_comes_before_the_path_and_the_systems_stand_in_needs_the_developer_tools() {
        let dir = tools(&["active/bin/python", "bin/python3"]);
        let active = dir.join("active").display().to_string();
        let path = dir.join("bin").display().to_string();
        let env = vec![("PATH".into(), path), ("VIRTUAL_ENV".into(), active)];
        let adapters = Adapters::with_tools(&Supervisor::new(), env, dir.to_path_buf());
        assert_eq!(adapters.python(&dir), Some(dir.join("active/bin/python")));

        let system = Adapters::with_tools(
            &Supervisor::new(),
            vec![("PATH".into(), "/usr/bin".into())],
            dir.to_path_buf(),
        );
        let tools_installed = std::process::Command::new("/usr/bin/xcode-select")
            .arg("-p")
            .output()
            .is_ok_and(|o| o.status.success());
        let expected = tools_installed.then(|| PathBuf::from("/usr/bin/python3"));
        assert_eq!(system.python(&dir), expected);
    }

    #[test]
    fn dlv_is_found_in_gos_bin_folder_when_the_path_lacks_it() {
        let dir = tools(&["gopath/bin/dlv"]);
        let gopath = dir.join("gopath").display().to_string();
        let go = dir.join("bin/go");
        ide_core::testing::executable(&go, format!("#!/bin/sh\necho '{gopath}:/elsewhere'\n"));
        let path = dir.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], dir.to_path_buf());
        let adapter = adapters.find(AdapterKind::Go, &dir).unwrap();
        assert_eq!(adapter.program(), Some(dir.join("gopath/bin/dlv").as_path()));
        assert_eq!(adapter.args()[0], "dap");
    }

    #[test]
    fn debugpy_runs_in_the_projects_python_and_its_absence_names_the_pip_command() {
        let dir = tools(&[]);
        let python = dir.join(".venv/bin/python");
        crate::stub_tests::script(&python, "[ \"$2\" = 'import debugpy' ] && [ -f \"${0%/*}/debugpy\" ]\n");
        let adapters = Adapters::with_tools(
            &Supervisor::new(),
            vec![("PATH".into(), String::new())],
            dir.to_path_buf(),
        );
        let missing = lacks(adapters.find(AdapterKind::Python, &dir));
        assert_eq!(
            missing.command,
            Some(format!("{} -m pip install debugpy", quoted(&python)))
        );
        assert_eq!(missing.needs, None);
        assert_eq!(
            missing.to_string(),
            format!(
                "debugpy is not installed; install it with: {} -m pip install debugpy",
                quoted(&python)
            )
        );

        std::fs::write(dir.join(".venv/bin/debugpy"), "").unwrap();
        let adapter = adapters.find(AdapterKind::Python, &dir).unwrap();
        assert_eq!(adapter.program(), Some(python.as_path()));
        assert_eq!(adapter.args(), ["-m", "debugpy.adapter"]);

        let elsewhere = tools(&[]);
        let none = lacks(adapters.find(AdapterKind::Python, &elsewhere));
        assert_eq!((none.program, none.needs), ("debugpy", Some("python3")));
        assert_eq!(none.to_string(), "debugpy is not installed; it needs python3");
    }

    #[test]
    fn a_python_that_refuses_pip_gets_debugpy_in_a_new_virtual_environment() {
        let dir = tools(&[]);
        let python = dir.join("bin/python3");
        crate::stub_tests::script(&python, "case \"$2\" in *EXTERNALLY-MANAGED*) exit 0;; esac\nexit 1\n");
        let path = dir.join("bin").display().to_string();
        let adapters = Adapters::with_tools(&Supervisor::new(), vec![("PATH".into(), path)], dir.to_path_buf());
        let root = dir.join("my project");
        std::fs::create_dir_all(&root).unwrap();
        let missing = lacks(adapters.find(AdapterKind::Python, &root));
        let venv = format!("'{}/.venv", root.display());
        assert_eq!(
            missing.command,
            Some(format!(
                "{} -m venv {venv}' && {venv}/bin/python' -m pip install debugpy",
                quoted(&python)
            ))
        );
    }

    #[test]
    fn a_path_with_a_space_or_quote_stays_one_shell_word() {
        assert_eq!(
            quoted(Path::new("/opt/homebrew/bin/python3")),
            "/opt/homebrew/bin/python3"
        );
        assert_eq!(quoted(Path::new("/a b/it's")), r"'/a b/it'\''s'");
    }

    #[test]
    fn an_installed_js_debug_runs_under_node_on_a_port_of_its_own() {
        let dir = tools(&["bin/node"]);
        let server = js_debug_server(&dir);
        ide_core::testing::write(&server, "");
        let path = dir.join("bin").display().to_string();
        let adapters = Adapters::with_tools(
            &Supervisor::new(),
            vec![("PATH".into(), path.clone())],
            dir.to_path_buf(),
        );
        let adapter = adapters.find(AdapterKind::JsDebug, &dir).unwrap();
        assert_eq!(adapter.program(), Some(dir.join("bin/node").as_path()));
        assert_eq!(adapter.args()[0], server.display().to_string());
        assert_eq!(adapter.args()[2], "127.0.0.1");
        assert_eq!(adapter.label, format!("js-debug {}", JS_DEBUG.version));
        assert_eq!(adapters.tools(), dir.path());
        assert_eq!(adapters.env(), [("PATH".to_string(), path)]);
    }

    #[test]
    fn lldb_dap_comes_from_the_selected_developer_tools_or_their_installation_is_offered() {
        let dir = tools(&[]);
        let adapters = Adapters::new(&Supervisor::new(), std::env::vars().collect());
        match adapters.find(AdapterKind::Lldb, &dir) {
            Ok(adapter) => {
                let program = adapter.program().unwrap();
                assert!(
                    !program.starts_with("/usr/bin") && program.ends_with("lldb-dap"),
                    "{program:?}"
                );
                assert_eq!(adapter.kind, AdapterKind::Lldb);
            }
            Err(error) => {
                let missing = lacks(Err(error));
                assert_eq!(missing.command.as_deref(), Some("xcode-select --install"));
                assert_eq!(
                    missing.to_string(),
                    "lldb-dap is not installed; install it with: xcode-select --install"
                );
            }
        }
        let fake = adapters.find(AdapterKind::Fake, &dir).unwrap();
        assert_eq!(fake.label, "fake");
    }
}
