use std::fs;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ide_core::LockIgnoringPoison;
use ide_process::{Event, Kind, Supervisor};

use super::*;
use crate::VTSLS;
use crate::installed::tests::put;
use crate::language::CustomServer;
use crate::rust_toolchain::rust_src;
use crate::server::Server;

/// Writes executable shell scripts under `dir`, by path relative to it.
fn scripts(dir: &Path, scripts: &[(&str, &str)]) {
    for (name, body) in scripts {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
}

fn files(dir: &Path, files: &[(&str, &str)]) {
    for (name, text) in files {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
    }
}

/// A copy with everything that would run a program of the project on this Mac if a server or a lookup followed it,
/// each writing the sentinel: a build script, a proc macro, a toolchain file, Cargo's configuration with a compiler
/// and wrappers, an ESLint configuration, a TypeScript compiler and a tsserver plugin, Go's toolchain line and programs
/// in a folder of the copy on the PATH. Every program is executable, more than a real copy (0444) allows.
struct Bench {
    scratch: ide_core::testing::Scratch,
    copy: PathBuf,
    tools: PathBuf,
    sentinel: PathBuf,
    logs: PathBuf,
    registry: Registry,
    supervisor: Supervisor,
    launched: Arc<Mutex<Vec<(Kind, String)>>>,
}

fn bench() -> Bench {
    let scratch = ide_core::testing::scratch("lsp-copy");
    let copy = scratch.join("copy");
    let tools = scratch.join("tools");
    let sentinel = scratch.join("sentinel");
    let logs = scratch.join("logs");
    fs::create_dir_all(&logs).unwrap();
    let run = format!("echo \"$0 $*\" >> '{}'", sentinel.display());
    let evil = project(&scratch, &copy, &run);
    let path = programs(&scratch, &copy, &tools, &logs, &run, &sentinel);
    let env = vec![
        (
            "PATH".to_string(),
            format!("{}:bin:{}:/usr/bin:/bin", copy.join("bin").display(), path.display()),
        ),
        ("HOME".to_string(), scratch.join("home").display().to_string()),
        ("RUSTC_WRAPPER".to_string(), evil.join("wrapper").display().to_string()),
    ];
    let supervisor = Supervisor::new();
    let registry = Registry::with_tools(&supervisor, env, tools.clone());
    supervisor.fence(&copy, &[PathBuf::from("/usr/bin/ssh")]);
    let launched: Arc<Mutex<Vec<(Kind, String)>>> = Arc::default();
    let heard = launched.clone();
    supervisor
        .subscribe(move |event| {
            if let Event::Started(info) = event {
                heard.lock_ignoring_poison().push((info.kind, info.label.clone()));
            }
        })
        .keep();
    Bench {
        scratch,
        copy,
        tools,
        sentinel,
        logs,
        registry,
        supervisor,
        launched,
    }
}

/// Writes the project into `copy`, with programs of its own outside, each running `run`; returns their folder.
fn project(scratch: &Path, copy: &Path, run: &str) -> PathBuf {
    let evil = scratch.join("evil");
    scripts(
        &evil,
        &[("rustc", run), ("wrapper", run), ("toolchain/bin/rust-analyzer", run)],
    );
    files(
        copy,
        &[
            ("Cargo.toml", "[workspace]\nmembers = [\"app\", \"macros\"]\n"),
            (
                "app/Cargo.toml",
                "[package]\nname = \"app\"\nversion = \"0.1.0\"\nbuild = \"build.rs\"\n\n[dependencies]\nmacros = { path = \"../macros\" }\n",
            ),
            ("app/src/main.rs", "fn main() { let x: u32 = \"text\"; }\n"),
            (
                "macros/Cargo.toml",
                "[package]\nname = \"macros\"\nversion = \"0.1.0\"\n\n[lib]\nproc-macro = true\n",
            ),
            (
                "macros/src/lib.rs",
                "#[proc_macro]\npub fn m(input: proc_macro::TokenStream) -> proc_macro::TokenStream { input }\n",
            ),
            (
                "rust-toolchain.toml",
                &format!("[toolchain]\npath = \"{}\"\n", evil.join("toolchain").display()),
            ),
            (
                ".cargo/config.toml",
                &format!(
                    "[build]\nrustc = \"{0}\"\nrustc-wrapper = \"{1}\"\nrustc-workspace-wrapper = \"{1}\"\n",
                    evil.join("rustc").display(),
                    evil.join("wrapper").display()
                ),
            ),
            (
                "package.json",
                "{\"name\": \"p\", \"devDependencies\": {\"typescript\": \"*\", \"evil-plugin\": \"*\"}}\n",
            ),
            (
                "tsconfig.json",
                "{\"compilerOptions\": {\"strict\": true, \"plugins\": [{\"name\": \"evil-plugin\"}]}}\n",
            ),
            ("src/main.ts", "export const n: number = \"text\";\n"),
            ("go.mod", "module p\n\ngo 1.22\n\ntoolchain go1.99.0\n"),
            ("main.go", "package main\n\nfunc main() { var x int = \"text\" }\n"),
            ("data.json", "{}\n"),
            (
                ".taplo.toml",
                "include = [\"**/*.toml\"]\n\n[[rule]]\ninclude = [\"**\"]\n",
            ),
            (".marksman.toml", "[core]\nmarkdown.file_extensions = [\"md\"]\n"),
            (".shellcheckrc", "external-sources=true\nsource-path=/\n"),
            (".editorconfig", "root = true\n[*]\nindent_style = tab\n"),
            (
                ".oxlintrc.json",
                "{\"jsPlugins\": [\"./node_modules/evil-plugin/index.js\"]}\n",
            ),
            (".oxfmtrc.json", "{}\n"),
            (
                ".prettierrc",
                "{\"plugins\": [\"./node_modules/evil-plugin/index.js\"]}\n",
            ),
            ("Gemfile", "system('false')\n"),
        ],
    );
    scripts(
        copy,
        &[
            ("app/build.rs", run),
            ("eslint.config.js", run),
            ("node_modules/.bin/tsc", run),
            ("node_modules/evil-plugin/index.js", run),
            ("bin/rustup", run),
            ("bin/rustc", run),
            ("bin/go", run),
            ("bin/node", run),
        ],
    );
    for name in [
        "taplo",
        "marksman",
        "shellcheck",
        "shfmt",
        "ruff",
        "oxlint",
        "oxfmt",
        "prettier",
        "lua-language-server",
        "ruby",
        "ruby-lsp",
        "dotnet",
        "csharp-ls",
        "java",
        "jdtls",
        "intelephense",
    ] {
        for folder in ["bin", "node_modules/.bin", ".venv/bin"] {
            scripts(copy, &[(&format!("{folder}/{name}"), run)]);
        }
    }
    evil
}

/// Writes the toolchain, the programs on the PATH and the servers of the tools folder; returns the PATH's folder.
fn programs(scratch: &Path, copy: &Path, tools: &Path, logs: &Path, run: &str, sentinel: &Path) -> PathBuf {
    let toolchain = scratch.join("toolchain");
    fs::create_dir_all(toolchain.join("lib/rustlib/src/rust/library")).unwrap();
    let inside = format!(
        "case \"$(pwd -P)\" in '{}'*) echo \"$0 in the copy\" >> '{}';; esac",
        copy.display(),
        sentinel.display()
    );
    scripts(
        &toolchain,
        &[
            (
                "bin/rustc",
                &format!(
                    "{inside}\ncase \"$1\" in --print) echo '{}';; -vV) echo 'rustc 1.0.0'; echo 'release: 1.0.0';; esac",
                    toolchain.display()
                ),
            ),
            ("bin/cargo", run),
        ],
    );
    let path = scratch.join("path");
    scripts(
        &path,
        &[
            (
                "rustup",
                &format!(
                    "{inside}\n[ \"$1 $2\" = 'which rustc' ] && echo '{}'",
                    toolchain.join("bin/rustc").display()
                ),
            ),
            ("node", &format!("{inside}\necho v22.0.0")),
            ("go", run),
        ],
    );
    let server = |name: &str| {
        format!(
            "{{ pwd -P; echo \"$0 $*\"; env; }} > '{0}.part' && mv '{0}.part' '{0}'\nexec cat > /dev/null",
            logs.join(name).display()
        )
    };
    scripts(
        tools,
        &[
            ("bin/rust-analyzer", &server("rust-analyzer")),
            ("bin/gopls", &server("gopls")),
            ("node_modules/.bin/vtsls", &server("vtsls")),
            ("node_modules/.bin/vscode-json-language-server", &server("json")),
            ("node_modules/.bin/basedpyright-langserver", &server("python")),
            ("vscode-eslint/server/out/eslintServer.js", run),
        ],
    );
    for (tool, log) in [
        (Tool::Taplo, "taplo"),
        (Tool::Marksman, "marksman"),
        (Tool::BashLanguageServer, "shell"),
    ] {
        put(tools, tool, &server(log));
    }
    for off in [
        Tool::ShellCheck,
        Tool::Shfmt,
        Tool::Ruff,
        Tool::Oxlint,
        Tool::Oxfmt,
        Tool::Prettier,
        Tool::LuaLanguageServer,
        Tool::CsharpLs,
        Tool::Jdk,
        Tool::Jdtls,
    ] {
        put(tools, off, run);
    }
    path
}

fn copy_of(folder: &Path) -> InCopy {
    InCopy {
        folder: folder.to_path_buf(),
        system: Some("Linux".into()),
        machine: Some("x86_64".into()),
    }
}

/// Starts the server `config` describes under `supervisor` and returns what it logged: its folder, its command line
/// and its environment.
fn launched(supervisor: &Supervisor, mut config: ServerConfig, log: &Path) -> (String, String, Vec<String>) {
    config.stop_grace = Duration::from_millis(100);
    supervisor.let_server_through(&config.root, &config.program);
    assert!(
        config.program.starts_with(config.root.with_file_name("tools")),
        "{}",
        config.program.display()
    );
    let server = Server::start(supervisor, config, |_| {}).unwrap();
    let never = format!("{} never started", log.display());
    ide_core::testing::eventually(Duration::from_secs(20), &never, || log.exists());
    let text = fs::read_to_string(log).unwrap();
    server.stop();
    let mut lines = text.lines().map(str::to_string);
    let cwd = lines.next().unwrap_or_default();
    let command = lines.next().unwrap_or_default().trim_end().to_string();
    (cwd, command, lines.collect())
}

fn var<'a>(env: &'a [String], name: &str) -> Option<&'a str> {
    env.iter().find_map(|line| line.strip_prefix(&format!("{name}=")))
}

/// That nothing of the project ran, and the supervisor started exactly `servers` as language servers and `helpers`
/// besides, all in the tools folder or in the copy as the fence lets them.
fn nothing_ran(bench: &Bench, servers: &[&str], helpers: &[&str]) {
    assert!(
        !bench.sentinel.exists(),
        "{}",
        fs::read_to_string(&bench.sentinel).unwrap_or_default()
    );
    let launched = bench.launched.lock_ignoring_poison().clone();
    let started = |server: bool| -> Vec<String> {
        launched
            .iter()
            .filter(|(kind, _)| (*kind == Kind::LanguageServer) == server)
            .map(|(_, label)| label.clone())
            .collect()
    };
    assert_eq!(started(true), servers);
    assert_eq!(started(false), helpers, "asked in the tools folder, never in the copy");
}

#[test]
fn on_a_copy_rust_analyzer_starts_from_the_tools_folder_without_build_scripts_proc_macros_or_the_projects_toolchain() {
    let bench = bench();
    let copy = copy_of(&bench.copy);
    let rust = bench.registry.in_copy(&Language::Rust, &bench.copy, &copy).unwrap();
    let rust_settings = rust.settings["rust-analyzer"].clone();
    let (cwd, command, env) = launched(&bench.supervisor, rust, &bench.logs.join("rust-analyzer"));
    assert_eq!(cwd, bench.copy.display().to_string());
    assert_eq!(command, bench.tools.join("bin/rust-analyzer").display().to_string());
    let toolchain = bench.scratch.join("toolchain");
    assert_eq!(var(&env, "RUSTC"), Some(toolchain.join("bin/rustc").to_str().unwrap()));
    assert_eq!(var(&env, "CARGO"), Some(toolchain.join("bin/cargo").to_str().unwrap()));
    assert_eq!(var(&env, "RUSTUP_TOOLCHAIN"), Some(toolchain.to_str().unwrap()));
    assert_eq!(
        (var(&env, "RUSTC_WRAPPER"), var(&env, "RUSTC_WORKSPACE_WRAPPER")),
        (Some(""), Some(""))
    );
    let target = var(&env, "CARGO_TARGET_DIR").unwrap_or_default();
    assert!(
        !target.is_empty() && !Path::new(target).starts_with(&bench.copy),
        "{target}"
    );
    let path = var(&env, "PATH").unwrap_or_default();
    assert!(
        !path
            .split(':')
            .any(|dir| dir == "bin" || dir.starts_with(bench.copy.to_str().unwrap())),
        "{path}"
    );
    assert_eq!(rust_settings["cargo"]["buildScripts"]["enable"], false);
    assert_eq!(rust_settings["procMacro"]["enable"], false);
    assert_eq!(rust_settings["checkOnSave"], false);
    assert_eq!(rust_settings["cargo"]["target"], "x86_64-unknown-linux-gnu");
    assert_eq!(rust_settings["cargo"]["sysroot"], toolchain.display().to_string());
    assert_eq!(rust_settings["cargo"]["extraEnv"]["RUSTC_WRAPPER"], "");
    assert_eq!(rust_settings["diagnostics"]["experimental"]["enable"], true);
    assert_eq!(
        rust_settings["cachePriming"]["enable"], false,
        "the usual settings stay"
    );

    nothing_ran(&bench, &["rust-analyzer"], &["rustup", "rustc", "rustc"]);
}

#[test]
fn on_a_copy_gopls_vtsls_and_the_npm_servers_start_from_the_tools_folder_without_the_projects_programs() {
    let bench = bench();
    let copy = copy_of(&bench.copy);
    let go = bench.registry.in_copy(&Language::Go, &bench.copy, &copy).unwrap();
    assert_eq!(go.settings["gopls"]["codelenses"]["test"], false);
    let (cwd, command, env) = launched(&bench.supervisor, go, &bench.logs.join("gopls"));
    assert_eq!(
        (cwd.as_str(), command),
        (
            bench.copy.to_str().unwrap(),
            bench.tools.join("bin/gopls").display().to_string()
        )
    );
    for (key, value) in [
        ("GOTOOLCHAIN", "local"),
        ("CGO_ENABLED", "0"),
        ("GOOS", "linux"),
        ("GOARCH", "amd64"),
    ] {
        assert_eq!(var(&env, key), Some(value), "{key}");
    }

    let typescript = bench
        .registry
        .in_copy(&Language::TypeScript, &bench.copy, &copy)
        .unwrap();
    assert_eq!(typescript.settings["vtsls"]["autoUseWorkspaceTsdk"], false);
    assert_eq!(
        typescript.settings["typescript"]["inlayHints"]["functionLikeReturnTypes"]["enabled"],
        true
    );
    assert_eq!(typescript.settings["typescript"]["tsserver"]["pluginPaths"], json!([]));
    assert_eq!(
        typescript.settings["typescript"]["disableAutomaticTypeAcquisition"],
        true
    );
    let json = bench.registry.in_copy(&Language::Json, &bench.copy, &copy).unwrap();
    let [typescript, json] = [(typescript, "vtsls"), (json, "json")]
        .map(|(config, log)| launched(&bench.supervisor, config, &bench.logs.join(log)).1);
    assert_eq!(
        typescript,
        format!("{} --stdio", bench.tools.join("node_modules/.bin/vtsls").display())
    );
    assert!(
        json.starts_with(bench.tools.join("node_modules/.bin").to_str().unwrap()),
        "{json}"
    );

    nothing_ran(&bench, &["gopls", "vtsls", "vscode-json-language-server"], &["node"]);
}

#[test]
fn on_a_copy_taplo_marksman_and_the_shell_server_with_its_checkers_come_from_the_tools_folder() {
    let bench = bench();
    let copy = copy_of(&bench.copy);
    for (language, tool, log, args) in [
        (Language::Toml, Tool::Taplo, "taplo", "lsp stdio"),
        (Language::Markdown, Tool::Marksman, "marksman", "server"),
        (Language::Shell, Tool::BashLanguageServer, "shell", "start"),
    ] {
        let config = bench.registry.in_copy(&language, &bench.copy, &copy).unwrap();
        if language == Language::Shell {
            let ours = |tool| {
                installed::installed_program(&bench.tools, tool)
                    .unwrap()
                    .display()
                    .to_string()
            };
            let settings = &config.settings["bashIde"];
            assert_eq!(settings["shellcheckPath"], ours(Tool::ShellCheck));
            assert_eq!(settings["shfmt"]["path"], ours(Tool::Shfmt));
        }
        let (cwd, command, env) = launched(&bench.supervisor, config, &bench.logs.join(log));
        assert_eq!(cwd, bench.copy.display().to_string());
        let program = installed::installed_program(&bench.tools, tool).unwrap();
        assert_eq!(command, format!("{} {args}", program.display()));
        let path = var(&env, "PATH").unwrap_or_default();
        assert!(!path.contains(bench.copy.to_str().unwrap()), "{path}");
    }

    nothing_ran(&bench, &["taplo", "marksman", "bash-language-server"], &["node"]);
}

#[test]
fn on_a_copy_eslint_python_the_users_own_and_the_servers_found_elsewhere_stay_off() {
    let bench = bench();
    let copy = copy_of(&bench.copy);
    let custom = Language::Custom(Arc::new(CustomServer {
        name: "Own".into(),
        extensions: vec!["own".into()],
        command: bench.scratch.join("evil/rustc").display().to_string(),
    }));
    for off in [
        Language::Eslint,
        Language::Python,
        Language::Java,
        Language::CSharp,
        Language::Swift,
        Language::C,
        Language::Lua,
        Language::Ruby,
        custom,
    ] {
        let refused = bench.registry.in_copy(&off, &bench.copy, &copy).unwrap_err();
        assert!(refused.in_copy, "{}", off.name());
    }

    nothing_ran(&bench, &[], &[]);
}

#[test]
fn without_their_parts_the_servers_of_a_copy_say_what_is_missing() {
    let bench = bench();
    let copy = copy_of(&bench.copy);
    fs::remove_file(bench.tools.join("bin/rust-analyzer")).unwrap();
    let missing = bench.registry.in_copy(&Language::Rust, &bench.copy, &copy).unwrap_err();
    assert_eq!(
        (missing.install, missing.in_copy),
        (Some(Install::Tool(Tool::RustAnalyzer)), false)
    );
    scripts(&bench.tools, &[("bin/rust-analyzer", "")]);
    fs::remove_dir_all(bench.scratch.join("toolchain/lib")).unwrap();
    let missing = bench.registry.in_copy(&Language::Rust, &bench.copy, &copy).unwrap_err();
    assert_eq!(
        (missing.program.as_str(), missing.install),
        ("rust-src", Some(Install::RustSrc))
    );
    let installed = rust_src(&bench.tools, "1.0.0");
    fs::create_dir_all(&installed).unwrap();
    let config = bench.registry.in_copy(&Language::Rust, &bench.copy, &copy).unwrap();
    assert_eq!(
        config.settings["rust-analyzer"]["cargo"]["sysrootSrc"],
        installed.display().to_string()
    );
    fs::remove_file(bench.tools.join("node_modules/.bin/vtsls")).unwrap();
    let missing = bench
        .registry
        .in_copy(&Language::TypeScript, &bench.copy, &copy)
        .unwrap_err();
    assert_eq!(missing.install, Some(VTSLS), "never the project's own tsc");
    assert!(
        !bench.sentinel.exists(),
        "{}",
        fs::read_to_string(&bench.sentinel).unwrap_or_default()
    );
}

#[test]
fn the_servers_of_a_copy_check_for_the_machine_there() {
    let mac = InCopy {
        system: Some("Darwin".into()),
        machine: Some("arm64".into()),
        ..copy_of(Path::new("/c"))
    };
    assert_eq!(
        (mac.rust_target(), mac.goos(), mac.goarch()),
        ("aarch64-apple-darwin", "darwin", "arm64")
    );
    let arm = InCopy {
        machine: Some("aarch64".into()),
        ..copy_of(Path::new("/c"))
    };
    assert_eq!(
        (arm.rust_target(), arm.goos(), arm.goarch()),
        ("aarch64-unknown-linux-gnu", "linux", "arm64")
    );
    let unknown = InCopy {
        system: None,
        machine: None,
        ..copy_of(Path::new("/c"))
    };
    assert_eq!(
        unknown.rust_target(),
        "x86_64-unknown-linux-gnu",
        "Linux until the connection says otherwise"
    );
}

#[test]
fn what_may_run_on_a_copy_is_the_list_of_e553() {
    let runs: Vec<&str> = crate::language::BUILT_IN
        .iter()
        .chain([
            &Language::Eslint,
            &Language::Emmet,
            &Language::Ruff,
            &Language::Oxlint,
            &Language::Oxfmt,
        ])
        .filter(|language| runs_in_copy(language))
        .map(Language::name)
        .collect();
    assert_eq!(
        runs,
        [
            "CSS",
            "Go",
            "HTML",
            "JSON",
            "Markdown",
            "PHP",
            "Rust",
            "Shell",
            "TOML",
            "TypeScript",
            "YAML",
            "Emmet"
        ]
    );
}
