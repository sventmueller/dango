//! What each server is started with beyond its program: its environment, its settings and its initialization options.

use std::path::Path;

use ide_process::tool;
use ide_tools::Tool;
use serde_json::json;

use super::php::PHPACTOR;
use super::{Launch, Registry};
use crate::installed;
use crate::language::Language;
use crate::state::ServerConfig;
use crate::toolchain;

impl Registry {
    /// The configuration to start `launch` in `root` with.
    pub fn config(&self, launch: &Launch, root: &Path) -> ServerConfig {
        self.config_in(launch, root, self.env.clone())
    }

    /// The configuration to start `launch` in `root` with `env` in place of the login shell's environment, such as
    /// one with what the project's direnv or mise files add (E376).
    pub fn config_in(&self, launch: &Launch, root: &Path, env: Vec<(String, String)>) -> ServerConfig {
        let env = if launch.language.may_need_node() {
            self.node.env(&env)
        } else {
            env
        };
        let mut config = ServerConfig::new(&launch.label, &launch.program, root, env);
        config.args.clone_from(&launch.args);
        config.update = launch.update;
        match launch.language {
            Language::Go => {
                let options = crate::server_settings::gopls();
                config.settings = json!({"gopls": options.clone()});
                config.initialization_options = Some(options);
            }
            Language::TypeScript => config.settings = crate::server_settings::typescript(),
            Language::Rust => {
                // Priming analyses every crate of the dependency graph up front, the largest part of rust-analyzer's
                // memory; without it only what the open files reach is analysed.
                // Its project symbol search finds only types unless told otherwise.
                let options = json!({
                    "cachePriming": {"enable": false},
                    "workspace": {"symbol": {"search": {"kind": "all_symbols"}}},
                });
                config.settings = json!({"rust-analyzer": options.clone()});
                config.initialization_options = Some(options);
            }
            Language::Json | Language::Css | Language::Html => {
                // The servers taken from VS Code format only when asked to at the start.
                config.initialization_options = Some(json!({"provideFormatter": true}));
                // Without settings the CSS and JSON servers check nothing.
                if launch.language == Language::Css {
                    let validate = json!({"validate": true});
                    config.settings = json!({"css": validate, "scss": validate, "less": validate});
                } else if launch.language == Language::Json {
                    config.settings = json!({"json": {"validate": {"enable": true}}});
                }
            }
            Language::Lua => {
                // The editor has no lexer for Lua, so the server colours its keywords, strings and numbers as well;
                // placeholders in completions and inlay hints are off in the server unless asked for.
                config.settings = json!({"Lua": {
                    "semantic": {"keyword": true},
                    "completion": {"callSnippet": "Replace"},
                    "hint": {"enable": true},
                }});
            }
            Language::Yaml => {
                // Otherwise the server fetches the schema catalog from schemastore.org whenever it starts.
                config.settings = json!({"yaml": {"schemaStore": {"enable": false}}});
            }
            // It explains only its rule codes, in place of what the language's server knows about the code; it has no
            // setting for that and leaves it to the client.
            Language::Ruff => config.withheld = &["hoverProvider"],
            Language::Eslint => config.settings = eslint_settings(root, tool::var(&config.env, "PATH")),
            Language::Php if launch.label != PHPACTOR => {
                // Otherwise intelephense keeps its index in the temporary folder and its global state in the home
                // folder itself.
                let storage = ide_core::paths::cache_dir().join("intelephense").display().to_string();
                config.initialization_options = Some(json!({"storagePath": storage, "globalStoragePath": storage}));
            }
            Language::CSharp => toolchain::find_dotnet(&mut config.env),
            Language::Ruby => {
                let gems = launch.program.parent().and_then(Path::parent);
                if let (Some(ruby), Some(gems)) = (&launch.ruby, gems) {
                    toolchain::ruby_lsp_env(&mut config.env, ruby, gems, root);
                }
            }
            Language::Shell => {
                let path = tool::var(&config.env, "PATH");
                let ours = |tool: Tool| {
                    tool::which(tool.pin().program, path)
                        .is_none()
                        .then(|| installed::installed_program(&self.tools, tool))
                        .flatten()
                        .map(|program| program.display().to_string())
                };
                let mut options = json!({});
                if let Some(program) = ours(Tool::ShellCheck) {
                    options["shellcheckPath"] = program.into();
                }
                if let Some(program) = ours(Tool::Shfmt) {
                    options["shfmt"] = json!({"path": program});
                }
                config.settings = json!({"bashIde": options});
            }
            Language::Java => {
                // jdtls keeps its workspace, one per project, in the folder `-data` names, by default in the
                // temporary folder.
                let data = ide_core::paths::cache_dir()
                    .join("jdtls")
                    .join(ide_core::paths::project_key(root));
                config.args.extend(["-data".into(), data.display().to_string()]);
                // Without it jdtls answers every signature help request with no signature.
                let options = json!({"signatureHelp": {"enabled": true}});
                config.settings = json!({"java": options.clone()});
                config.initialization_options = Some(json!({"settings": {"java": options}}));
            }
            _ => {}
        }
        config
    }
}

/// What the ESLint server asks for with an empty section (E132): it checks nothing without a complete object.
pub fn eslint_settings(root: &Path, path: Option<&str>) -> serde_json::Value {
    let node_path = tool::which("node", path)
        .and_then(|node| node.parent().map(|bin| bin.join("../lib/node_modules")))
        .map(|p| p.display().to_string());
    let name = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    json!({
        "validate": "on",
        "run": "onType",
        "packageManager": "npm",
        "useESLintClass": false,
        "useFlatConfig": crate::language::flat_config(root),
        "workingDirectory": {"mode": "auto"},
        "workspaceFolder": {"uri": crate::uri::from_path(root).as_str(), "name": name},
        "nodePath": node_path,
        "format": false,
        "quiet": false,
        "onIgnoredFiles": "off",
        "options": {},
        "rulesCustomizations": [],
        "problems": {"shortenToSingleLine": false},
        "codeAction": {
            "disableRuleComment": {"enable": true, "location": "separateLine", "commentStyle": "line"},
            "showDocumentation": {"enable": true}
        },
        "codeActionOnSave": {"enable": false, "mode": "all"}
    })
}
