//! Language servers on a remote workspace's copy (E213). The copy is never trusted, since nothing it configures may
//! run on this Mac (E209), so its servers come only from the app's tools folder, found without a look into the
//! project, and start with what keeps them from running the project's programs: rust-analyzer without build scripts,
//! proc macros and checks, its toolchain named by absolute paths and found in a neutral folder, as `rustup` in the
//! project would follow its `rust-toolchain.toml`; gopls without cgo and without fetching the toolchain `go.mod`
//! names; vtsls with TypeScript's own compiler and no plugins. ESLint, Python, the user's own servers and every server
//! found elsewhere stay off. The servers check for the system there, Linux unless the connection said otherwise, and
//! keep what they build outside the copy.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::{HELPER_TIMEOUT, Install, NotFound, Registry, Source, VTSLS, node_bin, tools_bin};
use crate::language::Language;
use crate::server::ServerConfig;
use ide_process::Supervisor;
use ide_process::tool::{self, Helper};

/// A remote workspace's copy on this Mac, as its language servers see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InCopy {
    /// The copy's folder, which the supervisor fences (E215).
    pub folder: PathBuf,
    /// The system there as `uname -s` names it, such as `Linux`; `None` before the connection looked.
    pub system: Option<String>,
    /// Its processor as `uname -m` names it, such as `x86_64`.
    pub machine: Option<String>,
}

impl InCopy {
    fn darwin(&self) -> bool {
        self.system.as_deref() == Some("Darwin")
    }

    fn arm(&self) -> bool {
        matches!(self.machine.as_deref(), Some("aarch64" | "arm64"))
    }

    /// The target rust-analyzer evaluates `cfg` for: the machine there.
    pub fn rust_target(&self) -> &'static str {
        match (self.darwin(), self.arm()) {
            (true, true) => "aarch64-apple-darwin",
            (true, false) => "x86_64-apple-darwin",
            (false, true) => "aarch64-unknown-linux-gnu",
            (false, false) => "x86_64-unknown-linux-gnu",
        }
    }

    /// `GOOS` of the machine there.
    pub fn goos(&self) -> &'static str {
        if self.darwin() { "darwin" } else { "linux" }
    }

    /// `GOARCH` of the machine there.
    pub fn goarch(&self) -> &'static str {
        if self.arm() { "arm64" } else { "amd64" }
    }
}

/// Whether the server of `language` may run on a copy at all: rust-analyzer, gopls, vtsls and the servers the app
/// installs with npm. Python's servers stay off, as they run the interpreter of the project's environment to find
/// its packages.
pub fn runs_in_copy(language: &Language) -> bool {
    match language {
        Language::Rust | Language::Go | Language::TypeScript => true,
        Language::Python | Language::Eslint | Language::Custom(_) => false,
        other => other.common().is_some_and(|common| common.npm.is_some()),
    }
}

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

/// `env` for a program on a copy: its PATH without relative folders or folders in the copy.
fn copy_env(env: &[(String, String)], copy: &InCopy) -> Vec<(String, String)> {
    env.iter()
        .map(|(key, value)| {
            if key != "PATH" {
                return (key.clone(), value.clone());
            }
            let kept: Vec<&str> = value
                .split(':')
                .filter(|dir| Path::new(dir).is_absolute() && !tool::lies_in(Path::new(dir), &copy.folder))
                .collect();
            (key.clone(), kept.join(":"))
        })
        .collect()
}

/// Sets `key` to `value` in `env`, in place of any value it had.
fn set(env: &mut Vec<(String, String)>, key: &str, value: impl Into<String>) {
    env.retain(|(k, _)| k != key);
    env.push((key.to_string(), value.into()));
}

/// Merges `extra` into the object `into`, key by key and deep.
fn merge(into: &mut Value, extra: Value) {
    match (into, extra) {
        (Value::Object(into), Value::Object(extra)) => {
            for (key, value) in extra {
                merge(into.entry(key).or_insert(Value::Null), value);
            }
        }
        (into, extra) => *into = extra,
    }
}

impl Registry {
    /// How the server for `language` starts in `root` of the remote workspace's copy `copy`, or why it does not; its
    /// program always lies in the tools folder, and the caller lets just that through the copy's fence (E215). Blocks
    /// while it asks the toolchain; call it off the main thread.
    pub fn in_copy(&self, language: &Language, root: &Path, copy: &InCopy) -> Result<ServerConfig, NotFound> {
        if !runs_in_copy(language) {
            return Err(NotFound {
                in_copy: true,
                ..NotFound::new(language, language.name(), None)
            });
        }
        let env = copy_env(&self.env, copy);
        match language {
            Language::Rust => self.rust_in_copy(root, copy, &env),
            Language::Go => self.gopls_in_copy(root, copy, &env),
            Language::TypeScript => self.vtsls_in_copy(root, &env),
            other => self.npm_in_copy(other, root, &env),
        }
    }

    /// The folder helpers such as `rustc --print sysroot` run in for a copy, where no project configures them.
    fn neutral(&self) -> Option<PathBuf> {
        std::fs::create_dir_all(&self.tools).ok()?;
        Some(self.tools.clone())
    }

    fn rust_in_copy(&self, root: &Path, copy: &InCopy, env: &[(String, String)]) -> Result<ServerConfig, NotFound> {
        let program = tools_bin(&self.tools, "rust-analyzer");
        if !tool::is_executable(&program) {
            return Err(NotFound::new(
                &Language::Rust,
                "rust-analyzer",
                Some(Install::RustAnalyzer),
            ));
        }
        let Some(toolchain) = self
            .neutral()
            .and_then(|neutral| toolchain(&self.supervisor, env, &neutral))
        else {
            return Err(NotFound {
                missing: Some("rustc"),
                ..NotFound::new(&Language::Rust, "rust-analyzer", None)
            });
        };
        let Some(src) = toolchain.src(&self.tools) else {
            return Err(match toolchain.stable() {
                true => NotFound::new(&Language::Rust, "rust-src", Some(Install::RustSrc)),
                false => NotFound {
                    hint: Some("rustup component add rust-src"),
                    ..NotFound::new(&Language::Rust, "rust-src", None)
                },
            });
        };
        let launch = Registry::launch(Language::Rust, program, &[], Source::Tools);
        let mut config = self.config(&launch, root);
        let target = ide_core::paths::cache_dir()
            .join("rust-analyzer")
            .join(ide_core::paths::project_key(root))
            .display()
            .to_string();
        // `.cargo/config.toml` may name programs as the compiler or its wrappers (stage 0 in docs/phase-16.md).
        let cargo_env = [
            ("RUSTC", toolchain.rustc.display().to_string()),
            ("CARGO", toolchain.cargo.display().to_string()),
            ("RUSTUP_TOOLCHAIN", toolchain.sysroot.display().to_string()),
            ("RUSTC_WRAPPER", String::new()),
            ("RUSTC_WORKSPACE_WRAPPER", String::new()),
            ("CARGO_TARGET_DIR", target.clone()),
        ];
        config.env = env.to_vec();
        for (key, value) in &cargo_env {
            set(&mut config.env, key, value.clone());
        }
        let extra: serde_json::Map<String, Value> = cargo_env
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String(value.clone())))
            .collect();
        let restricted = json!({
            "cargo": {
                "buildScripts": {"enable": false},
                "target": copy.rust_target(),
                "sysroot": toolchain.sysroot.display().to_string(),
                "sysrootSrc": src.display().to_string(),
                "targetDir": target,
                "extraEnv": extra,
            },
            "procMacro": {"enable": false},
            "checkOnSave": false,
            // With the standard library's source it also names unknown names and methods (stage 0).
            "diagnostics": {"experimental": {"enable": true}},
        });
        merge(&mut config.settings["rust-analyzer"], restricted.clone());
        if let Some(options) = config.initialization_options.as_mut() {
            merge(options, restricted);
        }
        Ok(config)
    }

    fn gopls_in_copy(&self, root: &Path, copy: &InCopy, env: &[(String, String)]) -> Result<ServerConfig, NotFound> {
        let program = tools_bin(&self.tools, "gopls");
        if !tool::is_executable(&program) {
            return Err(NotFound {
                missing: tool::which("go", tool::var(env, "PATH")).is_none().then_some("go"),
                ..NotFound::new(&Language::Go, "gopls", Some(Install::Gopls))
            });
        }
        let launch = Registry::launch(Language::Go, program, &[], Source::Tools);
        let mut config = self.config(&launch, root);
        // `GOTOOLCHAIN=local` keeps go from fetching and running the toolchain `go.mod` names; without cgo no C
        // compiler runs the flags a package's `#cgo` lines give.
        let go_env = [
            ("GOTOOLCHAIN", "local"),
            ("CGO_ENABLED", "0"),
            ("GOOS", copy.goos()),
            ("GOARCH", copy.goarch()),
        ];
        config.env = env.to_vec();
        for (key, value) in go_env {
            set(&mut config.env, key, value);
        }
        let extra: serde_json::Map<String, Value> = go_env
            .iter()
            .map(|(key, value)| ((*key).to_string(), Value::String((*value).to_string())))
            .collect();
        // The lenses that would run the project's generators, tests or cgo on this Mac.
        let restricted = json!({
            "env": extra,
            "codelenses": {
                "generate": false,
                "regenerate_cgo": false,
                "test": false,
                "run_govulncheck": false,
                "vulncheck": false,
            },
        });
        merge(&mut config.settings["gopls"], restricted.clone());
        if let Some(options) = config.initialization_options.as_mut() {
            merge(options, restricted);
        }
        Ok(config)
    }

    fn vtsls_in_copy(&self, root: &Path, env: &[(String, String)]) -> Result<ServerConfig, NotFound> {
        let not_found = NotFound::new(&Language::TypeScript, "vtsls", Some(VTSLS));
        if tool::which("node", tool::var(env, "PATH")).is_none() {
            return Err(NotFound {
                missing: Some("node"),
                ..not_found
            });
        }
        let program = node_bin(&self.tools, "vtsls");
        if !tool::is_executable(&program) {
            return Err(not_found);
        }
        let launch = Registry::launch(Language::TypeScript, program, &["--stdio"], Source::Tools);
        let mut config = self.config(&launch, root);
        // The compiler vtsls brings, never the project's, and no plugin a `tsconfig.json` names; type acquisition
        // would run npm.
        merge(
            &mut config.settings,
            json!({
                "typescript": {
                    "tsserver": {"pluginPaths": []},
                    "disableAutomaticTypeAcquisition": true,
                },
                "vtsls": {
                    "autoUseWorkspaceTsdk": false,
                    "tsserver": {"globalPlugins": []},
                },
            }),
        );
        config.env = env.to_vec();
        Ok(config)
    }

    fn npm_in_copy(
        &self,
        language: &Language,
        root: &Path,
        env: &[(String, String)],
    ) -> Result<ServerConfig, NotFound> {
        let Some(common) = language.common() else {
            return Err(NotFound::new(language, language.name(), None));
        };
        let (first, _) = common.programs[0];
        let install = common.npm.map(|package| Install::Npm {
            package,
            program: first,
        });
        if tool::which("node", tool::var(env, "PATH")).is_none() {
            return Err(NotFound {
                missing: Some("node"),
                ..NotFound::new(language, first, install)
            });
        }
        let found = common
            .programs
            .iter()
            .map(|(name, args)| (node_bin(&self.tools, name), *args))
            .find(|(program, _)| tool::is_executable(program));
        let Some((program, args)) = found else {
            return Err(NotFound::new(language, first, install));
        };
        let launch = Registry::launch(language.clone(), program, args, Source::Tools);
        let mut config = self.config(&launch, root);
        config.env = env.to_vec();
        Ok(config)
    }
}

#[cfg(test)]
mod tests;
