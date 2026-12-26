//! Language servers on a remote workspace's copy (E213). The copy is never trusted, since nothing it configures may
//! run on this Mac (E209), so its servers come only from the app's tools folder, found without a look into the
//! project, and start with what keeps them from running the project's programs: rust-analyzer without build scripts,
//! proc macros and checks, its toolchain named by absolute paths and found in a neutral folder, as `rustup` in the
//! project would follow its `rust-toolchain.toml`; gopls without cgo and without fetching the toolchain `go.mod`
//! names; vtsls with TypeScript's own compiler and no plugins. Which servers may run there at all is a list written out
//! below (E553); every server found elsewhere stays off. The servers check for the system there, Linux unless the connection said otherwise, and
//! keep what they build outside the copy.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use ide_process::tool;
use ide_tools::Tool;

use super::{NotFound, Registry, Source};
use crate::choices::merge;
use crate::install::Install;
use crate::installed;
use crate::language::Language;
use crate::rust_toolchain::toolchain;
use crate::state::ServerConfig;
use crate::toolchain::set;

/// A remote workspace's copy on this Mac, as its language servers see it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InCopy {
    /// The copy's folder, which the supervisor fences.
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

/// Whether the server of `language` may run on a copy at all. A server is on the list once its trap in the tests stayed
/// empty: it runs no program and loads no code the project names. Python's servers are not, as they run the interpreter
/// of the project's environment to find its packages.
pub fn runs_in_copy(language: &Language) -> bool {
    match language {
        Language::Rust
        | Language::Go
        | Language::TypeScript
        | Language::Shell
        | Language::Yaml
        | Language::Json
        | Language::Css
        | Language::Html
        | Language::Php
        | Language::Emmet
        | Language::Toml
        | Language::Markdown => true,
        Language::Python
        | Language::C
        | Language::Swift
        | Language::Lua
        | Language::Ruby
        | Language::CSharp
        | Language::Java
        | Language::Eslint
        | Language::Ruff
        | Language::Oxlint
        | Language::Oxfmt
        | Language::Custom(_)
        | Language::Packaged(_) => false,
    }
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

impl Registry {
    /// How the server for `language` starts in `root` of the remote workspace's copy `copy`, or why it does not; its
    /// program always lies in the tools folder, and the caller lets just that through the copy's fence. Blocks while it
    /// asks the toolchain; call it off the main thread.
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
            other => self.common_in_copy(other, root, &env),
        }
    }

    /// The folder helpers such as `rustc --print sysroot` run in for a copy, where no project configures them.
    fn neutral(&self) -> Option<PathBuf> {
        std::fs::create_dir_all(&self.tools)
            .inspect_err(|error| ide_core::diag::report("making the tools folder", error))
            .ok()?;
        Some(self.tools.clone())
    }

    fn rust_in_copy(&self, root: &Path, copy: &InCopy, env: &[(String, String)]) -> Result<ServerConfig, NotFound> {
        let program = installed::installed_program(&self.tools, Tool::RustAnalyzer)
            .ok_or_else(|| NotFound::tool(&Language::Rust, "rust-analyzer", Tool::RustAnalyzer))?;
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
        let mut config = self.config_in(&launch, root, env.to_vec());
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
        let Some(program) = installed::installed_program(&self.tools, Tool::Gopls) else {
            let missing = NotFound::tool(&Language::Go, "gopls", Tool::Gopls);
            return Err(match tool::which("go", tool::var(env, "PATH")) {
                Some(_) => missing,
                None => missing.without("go"),
            });
        };
        let launch = Registry::launch(Language::Go, program, &[], Source::Tools);
        let mut config = self.config_in(&launch, root, env.to_vec());
        // `GOTOOLCHAIN=local` keeps go from fetching and running the toolchain `go.mod` names; without cgo no C
        // compiler runs the flags a package's `#cgo` lines give.
        let go_env = [
            ("GOTOOLCHAIN", "local"),
            ("CGO_ENABLED", "0"),
            ("GOOS", copy.goos()),
            ("GOARCH", copy.goarch()),
        ];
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
        let missing = NotFound::tool(&Language::TypeScript, "vtsls", Tool::Vtsls);
        if self.node.find(env).is_none() {
            return Err(missing.without("node"));
        }
        let program = installed::installed_program(&self.tools, Tool::Vtsls).ok_or(missing)?;
        let launch = Registry::launch(Language::TypeScript, program, &["--stdio"], Source::Tools);
        let mut config = self.config_in(&launch, root, self.node.env(env));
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
        Ok(config)
    }

    /// The server of a common language, which needs nothing kept from it.
    fn common_in_copy(
        &self,
        language: &Language,
        root: &Path,
        env: &[(String, String)],
    ) -> Result<ServerConfig, NotFound> {
        let (Some(common), Some(tool)) = (language.common(), language.tool()) else {
            return Err(NotFound::new(language, language.name(), None));
        };
        let (name, args) = common.programs[0];
        let missing = NotFound::tool(language, name, tool);
        if tool.runs_on_node() && self.node.find(env).is_none() {
            return Err(missing.without("node"));
        }
        let program = installed::program(&self.tools, tool, None, Some(name)).ok_or(missing)?;
        let launch = Registry::launch(language.clone(), program, args, Source::Tools);
        Ok(self.config_in(&launch, root, env.to_vec()))
    }
}

#[cfg(test)]
mod tests;
