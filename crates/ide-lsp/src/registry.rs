//! Where the program of a language's server is: found on the login shell's PATH, through `rustup`, `go env` or
//! `xcrun`, in the project, in the app's tools folder, or as the user's settings name it.
//!
//! Only for trusted folders. Finding and starting a server runs code the project controls: `rustup` honours the
//! project's toolchain file, gopls and rust-analyzer run the project's build files, and the TypeScript server may be
//! the project's own `node_modules/.bin/tsc`. The caller decides about trust before it calls anything here; for an
//! untrusted folder it must not. A remote workspace's copy, which is never trusted, has its own way in `copy`.

mod copy;
mod overview;
mod php;
mod probe;
mod settings;
mod side;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use ide_core::LockIgnoringPoison;
use ide_net::Net;
use ide_process::Supervisor;
use ide_process::tool::{self, Helper};
use ide_tools::Tool;

use crate::choices::PhpServer;
use crate::install::{Install, Installer, VTSLS};
use crate::installed;
use crate::language::{Common, CustomServer, Language};
use crate::toolchain;

pub use copy::{InCopy, runs_in_copy};
pub use overview::{Part, Row};
pub use settings::eslint_settings;
pub use side::{Role, helpers};

/// How long a helper such as `go env` or `rustup which` may take.
const HELPER_TIMEOUT: Duration = Duration::from_secs(20);

/// Where a server's program was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// On the login shell's PATH.
    Path,
    /// In `$(go env GOPATH)/bin`.
    GoPath,
    /// Through `rustup`, for the project's toolchain.
    Rustup,
    /// In the app's tools folder, installed by the app.
    Tools,
    /// The project's own: a checker, a formatter or the TypeScript compiler, which speaks the protocol since TypeScript 7.
    Project,
    /// From Apple's developer tools, through `xcrun`.
    Xcode,
    /// As the user's settings name it.
    Settings,
}

/// How to start a server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub(crate) language: Language,
    pub program: PathBuf,
    pub args: Vec<String>,
    /// What the activity view shows.
    pub label: String,
    pub source: Source,
    /// The ruby that runs it, when the app installed it.
    pub(crate) ruby: Option<PathBuf>,
    /// The pinned version of the server, when an earlier one the app installed runs until that is there.
    pub(crate) update: Option<Install>,
}

/// No server was found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotFound {
    pub language: Language,
    /// The server's program, as the status bar names it.
    pub program: String,
    /// What the app can install, if anything.
    pub install: Option<Install>,
    /// A program that installing or running it needs and the login shell's PATH lacks, such as `go` or `node`; the app
    /// downloads a missing `node` along with the server it installs (E375).
    pub missing: Option<&'static str>,
    /// The command the user installs what is missing with, when the app cannot.
    pub hint: Option<&'static str>,
    /// Its server does not run on a remote workspace's copy (E213).
    pub in_copy: bool,
}

impl NotFound {
    fn new(language: &Language, program: &str, install: Option<Install>) -> NotFound {
        NotFound {
            language: language.clone(),
            program: program.to_string(),
            install,
            missing: None,
            hint: None,
            in_copy: false,
        }
    }

    /// `tool`, which brings the server `program` of `language`, is not installed.
    fn tool(language: &Language, program: &str, tool: Tool) -> NotFound {
        NotFound::new(language, program, Some(Install::Tool(tool)))
    }

    /// The same, where `missing`, which it needs, is not there either.
    fn without(self, missing: &'static str) -> NotFound {
        NotFound {
            missing: Some(missing),
            hint: self.toolchain_hint(),
            ..self
        }
    }

    /// The command that installs the toolchain the tool needs.
    fn toolchain_hint(&self) -> Option<&'static str> {
        match self.install {
            Some(Install::Tool(tool)) => tool.pin().toolchain.map(|needed| needed.hint),
            _ => None,
        }
    }

    /// Whether the app can install the server now: all it needs is there, or comes along as Node.js does.
    pub fn installable(&self) -> Option<Install> {
        self.install
            .filter(|_| !self.in_copy && matches!(self.missing, None | Some("node")))
    }
}

/// Finds servers with the login shell's environment, never the app's own.
pub struct Registry {
    supervisor: Supervisor,
    env: Vec<(String, String)>,
    tools: PathBuf,
    /// Whether a TypeScript compiler speaks the protocol, by its path, for its modification time.
    probes: Mutex<HashMap<PathBuf, (Option<SystemTime>, bool)>>,
    /// The node the npm servers run with: the login shell's, or the one the app downloaded (E375).
    node: Arc<ide_net::node::Resolver>,
}

impl Registry {
    /// A registry using `env`, the login shell's environment, and the app's tools folder.
    pub fn new(supervisor: &Supervisor, env: Vec<(String, String)>) -> Registry {
        Registry::with_tools(supervisor, env, default_tools())
    }

    /// A registry with another tools folder, for tests.
    pub fn with_tools(supervisor: &Supervisor, env: Vec<(String, String)>, tools: PathBuf) -> Registry {
        Registry {
            supervisor: supervisor.clone(),
            env,
            node: Arc::new(ide_net::node::Resolver::new(supervisor, tools.clone())),
            tools,
            probes: Mutex::default(),
        }
    }

    pub fn tools(&self) -> &Path {
        &self.tools
    }

    /// An installer into its tools folder with its environment, using `net` for downloads.
    pub fn installer(&self, net: Arc<dyn Net>) -> Installer {
        Installer::with_node(
            &self.supervisor,
            self.env.clone(),
            self.tools.clone(),
            net,
            self.node.clone(),
        )
    }

    /// The server for `language` in `root`, which lies in the trusted folder `trusted`. Blocks while it runs helpers
    /// such as `rustup which`; call it off the main thread.
    pub fn find(&self, language: &Language, root: &Path, trusted: &Path) -> Result<Launch, NotFound> {
        match language {
            Language::Go => self.gopls(),
            Language::Rust => self.rust_analyzer(root),
            Language::TypeScript => self.typescript(root, trusted),
            Language::Custom(server) => self.custom(language, server),
            Language::Eslint => self.eslint(),
            Language::Ruff => self.side_server(language, Tool::Ruff, root, trusted),
            Language::Oxlint => self.side_server(language, Tool::Oxlint, root, trusted),
            Language::Oxfmt => self.side_server(language, Tool::Oxfmt, root, trusted),
            Language::Php => self.php(&PhpServer::Automatic, root),
            other => match other.common() {
                Some(common) => self.common(other, &common, root),
                None => Err(NotFound::new(other, other.name(), None)),
            },
        }
    }

    /// The ESLint server the app built into its tools folder, run with node.
    fn eslint(&self) -> Result<Launch, NotFound> {
        let missing = NotFound::tool(&Language::Eslint, "ESLint", Tool::Eslint);
        let Some(node) = self.node.find(&self.env) else {
            return Err(missing.without("node"));
        };
        let script = installed::installed_program(&self.tools, Tool::Eslint).ok_or(missing)?;
        Ok(Launch {
            args: vec![script.display().to_string(), "--stdio".into()],
            label: "eslint".into(),
            update: self.update(Tool::Eslint, None),
            ..Registry::launch(Language::Eslint, node.node, &[], Source::Tools)
        })
    }

    /// `env` with the node the app found or downloaded, for the checkers and formatters that are scripts for it. Blocks
    /// while it asks node for its version; call it off the main thread.
    pub fn with_node(&self, env: &[(String, String)]) -> Vec<(String, String)> {
        self.node.env(env)
    }

    fn path(&self) -> Option<&str> {
        tool::var(&self.env, "PATH")
    }

    fn home(&self) -> PathBuf {
        tool::var(&self.env, "HOME").map_or_else(ide_core::paths::home, PathBuf::from)
    }

    fn job(&self) -> Helper<'_> {
        Helper {
            supervisor: &self.supervisor,
            env: &self.env,
            timeout: HELPER_TIMEOUT,
            cancel: None,
        }
    }

    fn launch(language: Language, program: PathBuf, args: &[&str], source: Source) -> Launch {
        let label = program
            .file_name()
            .map_or_else(|| program.display().to_string(), |n| n.to_string_lossy().into_owned());
        Launch {
            language,
            program,
            args: args.iter().map(ToString::to_string).collect(),
            label,
            source,
            ruby: None,
            update: None,
        }
    }

    /// A common language's server: on the PATH, from Apple's developer tools, or installed into the tools folder.
    fn common(&self, language: &Language, common: &Common, root: &Path) -> Result<Launch, NotFound> {
        for (name, args) in common.programs {
            let Some(program) = tool::which(name, self.path()) else {
                continue;
            };
            // /usr/bin/clangd and its kind only stand in for the developer tools, and ask to install them when
            // they are missing.
            if common.xcode && program.starts_with("/usr/bin") {
                if let Some(real) = self.xcrun(name) {
                    return Ok(Registry::launch(language.clone(), real, args, Source::Xcode));
                }
                continue;
            }
            return Ok(Registry::launch(language.clone(), program, args, Source::Path));
        }
        let home = self.home();
        for dir in common.dirs {
            for (name, args) in common.programs {
                let program = home.join(dir).join(name);
                if tool::is_executable(&program) {
                    return Ok(Registry::launch(language.clone(), program, args, Source::Path));
                }
            }
        }
        let (first, args) = common.programs[0];
        match language.tool() {
            Some(tool) => self.ours(language, tool, (first, args), root),
            None => Err(NotFound {
                hint: Some("xcode-select --install"),
                ..NotFound::new(language, first, None)
            }),
        }
    }

    /// The server `name` with `args` that `tool` brings, from the tools folder, for the project at `root`.
    fn ours(
        &self,
        language: &Language,
        tool: Tool,
        (name, args): (&str, &[&str]),
        root: &Path,
    ) -> Result<Launch, NotFound> {
        let missing = NotFound::tool(language, name, tool);
        if tool == Tool::Jdtls {
            return self.jdtls().ok_or(missing);
        }
        let toolchain = match tool.pin().toolchain {
            None => None,
            Some(needed) => match toolchain::find(&self.job(), tool, root) {
                Some(found) => Some(found),
                None => return Err(missing.without(needed.program)),
            },
        };
        if tool.runs_on_node() && self.node.find(&self.env).is_none() {
            return Err(missing.without("node"));
        }
        let variant = toolchain.as_ref().and_then(|found| found.variant.as_deref());
        let program = installed::program(&self.tools, tool, variant, Some(name)).ok_or(missing)?;
        Ok(Launch {
            update: self.update(tool, variant),
            ruby: toolchain.filter(|_| tool == Tool::RubyLsp).map(|found| found.program),
            ..Registry::launch(language.clone(), program, args, Source::Tools)
        })
    }

    /// The pinned version of `tool`, unless it is there.
    fn update(&self, tool: Tool, variant: Option<&str>) -> Option<Install> {
        installed::pinned(&self.tools, tool, variant, None)
            .is_none()
            .then_some(Install::Tool(tool))
    }

    /// jdtls from the tools folder on the JDK installed for it, started as its own script does.
    fn jdtls(&self) -> Option<Launch> {
        let launcher = installed::installed_program(&self.tools, Tool::Jdtls)?;
        let java = installed::installed_program(&self.tools, Tool::Jdk)?;
        let folder = launcher.parent()?.parent()?;
        let shared = folder.join(match std::env::consts::ARCH {
            "aarch64" => "config_mac_arm",
            _ => "config_mac",
        });
        // Equinox writes into its configuration, which the installation's must not take.
        let own = ide_core::paths::cache_dir()
            .join("jdtls-configuration")
            .join(folder.file_name()?);
        let mut launch = Registry::launch(Language::Java, java, &[], Source::Tools);
        launch.label = "jdtls".into();
        launch.args = [
            "-Declipse.application=org.eclipse.jdt.ls.core.id1",
            "-Dosgi.bundles.defaultStartLevel=4",
            "-Declipse.product=org.eclipse.jdt.ls.core.product",
            "-Dosgi.checkConfiguration=true",
            &format!("-Dosgi.sharedConfiguration.area={}", shared.display()),
            "-Dosgi.sharedConfiguration.area.readOnly=true",
            "-Dosgi.configuration.cascaded=true",
            "-Djdk.xml.maxGeneralEntitySizeLimit=0",
            "-Djdk.xml.totalEntitySizeLimit=0",
            "--add-modules=ALL-SYSTEM",
            "--add-opens",
            "java.base/java.util=ALL-UNNAMED",
            "--add-opens",
            "java.base/java.lang=ALL-UNNAMED",
            "-jar",
            &launcher.display().to_string(),
            "-configuration",
            &own.display().to_string(),
        ]
        .map(ToString::to_string)
        .to_vec();
        launch.update = self
            .update(Tool::Jdtls, None)
            .or_else(|| self.update(Tool::Jdk, None))
            .map(|_| Install::Tool(Tool::Jdtls));
        Some(launch)
    }

    /// Where `xcrun` finds `name` in the selected developer tools; `None` without them, never asking to install them.
    fn xcrun(&self, name: &str) -> Option<PathBuf> {
        let home = self.home();
        let selected = self
            .job()
            .run(Path::new("/usr/bin/xcode-select"), &["-p"], &home, &mut |_| {})
            .ok()?;
        if !selected.succeeded() {
            return None;
        }
        let found = self
            .job()
            .run(Path::new("/usr/bin/xcrun"), &["--find", name], &home, &mut |_| {})
            .ok()
            .filter(tool::Output::succeeded)?;
        let program = PathBuf::from(found.stdout.trim());
        tool::is_executable(&program).then_some(program)
    }

    /// A server the user set up: its program by path, with `~` for the home folder, or by name on the PATH or in the
    /// tools folder.
    fn custom(&self, language: &Language, server: &CustomServer) -> Result<Launch, NotFound> {
        let words = server.words();
        let Some((first, args)) = words.split_first() else {
            return Err(NotFound::new(language, &server.command, None));
        };
        let program = if first.contains('/') {
            let path = match first.strip_prefix("~/") {
                Some(rest) => self.home().join(rest),
                None => PathBuf::from(first),
            };
            tool::is_executable(&path).then_some(path)
        } else {
            tool::which(first, self.path()).or_else(|| self.any_installed(first))
        };
        let Some(program) = program else {
            return Err(NotFound::new(language, first, None));
        };
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Ok(Registry::launch(language.clone(), program, &args, Source::Settings))
    }

    /// The program `name` in the tools folder: one put there by hand, else one a tool brings, except the Java of jdtls
    /// and what needs the user's toolchain.
    fn any_installed(&self, name: &str) -> Option<PathBuf> {
        let by_hand = self.tools.join("bin").join(name);
        if tool::is_executable(&by_hand) {
            return Some(by_hand);
        }
        Tool::ALL
            .into_iter()
            .filter(|tool| {
                !matches!(
                    tool,
                    Tool::Jdk | Tool::Jdtls | Tool::Eslint | Tool::RubyLsp | Tool::CsharpLs
                )
            })
            .find_map(|tool| installed::program(&self.tools, tool, None, Some(name)))
    }

    fn gopls(&self) -> Result<Launch, NotFound> {
        if let Some(program) = tool::which("gopls", self.path()) {
            return Ok(Registry::launch(Language::Go, program, &[], Source::Path));
        }
        let go = tool::which("go", self.path());
        let gopath = match &go {
            Some(go) => self
                .job()
                .run(go, &["env", "GOPATH"], &self.home(), &mut |_| {})
                .ok()
                .filter(tool::Output::succeeded)
                .map(|output| output.stdout.trim().to_string())
                .unwrap_or_default(),
            None => self.home().join("go").display().to_string(),
        };
        let in_gopath = gopath
            .split(':')
            .filter(|dir| !dir.is_empty())
            .map(|dir| Path::new(dir).join("bin/gopls"))
            .find(|p| tool::is_executable(p));
        if let Some(program) = in_gopath {
            return Ok(Registry::launch(Language::Go, program, &[], Source::GoPath));
        }
        let missing = NotFound::tool(&Language::Go, "gopls", Tool::Gopls);
        match installed::installed_program(&self.tools, Tool::Gopls) {
            Some(ours) => Ok(Launch {
                update: self.update(Tool::Gopls, None).filter(|_| go.is_some()),
                ..Registry::launch(Language::Go, ours, &[], Source::Tools)
            }),
            None if go.is_none() => Err(missing.without("go")),
            None => Err(missing),
        }
    }

    fn rust_analyzer(&self, root: &Path) -> Result<Launch, NotFound> {
        let rustup = tool::which("rustup", self.path()).or_else(|| {
            let candidate = self.home().join(".cargo/bin/rustup");
            tool::is_executable(&candidate).then_some(candidate)
        });
        if let Some(rustup) = rustup
            && let Ok(output) = self.job().run(&rustup, &["which", "rust-analyzer"], root, &mut |_| {})
            && output.succeeded()
        {
            let program = PathBuf::from(output.stdout.trim());
            if tool::is_executable(&program) {
                return Ok(Registry::launch(Language::Rust, program, &[], Source::Rustup));
            }
        }
        // rustup puts a proxy called rust-analyzer on PATH that fails while the component is not installed.
        if let Some(program) = tool::which("rust-analyzer", self.path())
            && self.runs(&program, root)
        {
            return Ok(Registry::launch(Language::Rust, program, &[], Source::Path));
        }
        self.ours(&Language::Rust, Tool::RustAnalyzer, ("rust-analyzer", &[]), root)
    }

    /// Whether `program --version` succeeds.
    fn runs(&self, program: &Path, dir: &Path) -> bool {
        self.job()
            .run(program, &["--version"], dir, &mut |_| {})
            .is_ok_and(|output| output.succeeded())
    }

    fn typescript(&self, root: &Path, trusted: &Path) -> Result<Launch, NotFound> {
        let tsc = root
            .ancestors()
            .take_while(|dir| dir.starts_with(trusted))
            .map(|dir| dir.join("node_modules/.bin/tsc"))
            .find(|p| tool::is_executable(p));
        if let Some(tsc) = tsc
            && self.node.find(&self.env).is_some()
            && self.speaks_lsp(&tsc, root)
        {
            let mut launch = Registry::launch(Language::TypeScript, tsc, &["--lsp", "--stdio"], Source::Project);
            launch.label = "tsc --lsp".to_string();
            return Ok(launch);
        }
        self.vtsls(root)
    }

    /// The server for TypeScript that takes plugins of others, whatever the project's own TypeScript can do; blocks as
    /// [`Registry::find`].
    pub fn vtsls(&self, root: &Path) -> Result<Launch, NotFound> {
        if self.node.find(&self.env).is_none() {
            return Err(NotFound {
                missing: Some("node"),
                ..NotFound::new(&Language::TypeScript, "vtsls", Some(VTSLS))
            });
        }
        let ours = self.ours(&Language::TypeScript, Tool::Vtsls, ("vtsls", &["--stdio"]), root);
        if ours.is_ok() {
            return ours;
        }
        if let Some(program) = tool::which("vtsls", self.path()) {
            return Ok(Registry::launch(
                Language::TypeScript,
                program,
                &["--stdio"],
                Source::Path,
            ));
        }
        ours
    }

    /// Whether the TypeScript compiler `tsc` answers `initialize` when started with `--lsp --stdio`; remembered
    /// until the file changes, unless it gave no answer at all.
    fn speaks_lsp(&self, tsc: &Path, root: &Path) -> bool {
        let key = fs::canonicalize(tsc).unwrap_or_else(|_| tsc.to_path_buf());
        let stamp = fs::metadata(&key).and_then(|m| m.modified()).ok();
        if let Some((seen, answer)) = self.probes.lock_ignoring_poison().get(&key)
            && *seen == stamp
        {
            return *answer;
        }
        let Some(answer) = probe::probe(&self.supervisor, &self.node.env(&self.env), tsc, root) else {
            return false;
        };
        self.probes.lock_ignoring_poison().insert(key, (stamp, answer));
        answer
    }
}

/// The app's tools folder: `<data folder>/tools`.
pub fn default_tools() -> PathBuf {
    ide_core::paths::tools_dir()
}

#[cfg(test)]
mod tests;
