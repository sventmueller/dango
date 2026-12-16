use super::*;

fn tools(files: &[&str]) -> ide_core::testing::Scratch {
    let dir = ide_core::testing::scratch("lsp-registry");
    for file in files {
        let path = dir.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let body = if path.ends_with("node") {
            "#!/bin/sh\necho v22.0.0\n"
        } else {
            ""
        };
        fs::write(&path, body).unwrap();
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
    dir
}

fn registry(tools: &Path, path: &str) -> Registry {
    let env = vec![
        ("PATH".to_string(), path.to_string()),
        ("HOME".to_string(), "/nonexistent".to_string()),
    ];
    Registry::with_tools(&Supervisor::new(), env, tools.to_path_buf())
}

#[test]
fn servers_are_looked_for_on_the_given_path_and_in_the_tools_folder_only() {
    let tools = tools(&["bin/gopls"]);
    let registry = registry(&tools, "/nonexistent");
    let found = registry.find(&Language::Go, &tools, &tools).unwrap();
    assert_eq!((found.program, found.source), (tools.join("bin/gopls"), Source::Tools));
    let missing = registry.find(&Language::Rust, &tools, &tools).unwrap_err();
    assert_eq!(missing.install, Some(Install::RustAnalyzer));
    let no_node = registry.find(&Language::TypeScript, &tools, &tools).unwrap_err();
    assert_eq!(no_node.missing, Some("node"));
}

#[test]
fn a_common_server_is_found_on_the_path_in_its_order_of_preference() {
    let tools = tools(&["path/pylsp", "path/pyright-langserver"]);
    let registry = registry(&tools, &tools.join("path").display().to_string());
    let found = registry.find(&Language::Python, &tools, &tools).unwrap();
    assert_eq!(found.program, tools.join("path/pyright-langserver"));
    assert_eq!((found.args, found.source), (vec!["--stdio".to_string()], Source::Path));
}

#[test]
fn a_missing_npm_server_is_offered_for_installation_and_found_there_afterwards() {
    let node = tools(&["path/node"]);
    let path = node.join("path").display().to_string();
    let missing = registry(&node, &path).find(&Language::Json, &node, &node).unwrap_err();
    assert_eq!(
        missing.install,
        Some(Install::Npm {
            package: "vscode-langservers-extracted",
            program: "vscode-json-language-server"
        })
    );
    assert_eq!(missing.missing, None);
    let installed = tools(&["path/node", "node_modules/.bin/vscode-css-language-server"]);
    let path = installed.join("path").display().to_string();
    let found = registry(&installed, &path)
        .find(&Language::Css, &installed, &installed)
        .unwrap();
    assert_eq!(found.source, Source::Tools);
    let no_node = registry(&installed, "/nonexistent")
        .find(&Language::Css, &installed, &installed)
        .unwrap_err();
    assert_eq!(no_node.missing, Some("node"), "the installed server needs node to run");
}

#[test]
fn a_server_the_app_cannot_install_names_the_command_that_does() {
    let tools = tools(&[]);
    let missing = registry(&tools, "/nonexistent")
        .find(&Language::Markdown, &tools, &tools)
        .unwrap_err();
    assert_eq!(
        (missing.program.as_str(), missing.install, missing.hint),
        ("marksman", None, Some("brew install marksman"))
    );
}

#[test]
fn the_users_server_runs_as_its_command_line_says() {
    let tools = tools(&["path/elixir-ls", "My Tools/srv"]);
    let registry = registry(&tools, &tools.join("path").display().to_string());
    let server = |command: String| {
        Language::Custom(std::sync::Arc::new(CustomServer {
            name: "Elixir".into(),
            extensions: vec!["ex".into()],
            command,
        }))
    };
    let by_name = registry
        .find(&server("elixir-ls --stdio".into()), &tools, &tools)
        .unwrap();
    assert_eq!(by_name.program, tools.join("path/elixir-ls"));
    assert_eq!(
        (by_name.args, by_name.source),
        (vec!["--stdio".to_string()], Source::Settings)
    );
    let by_path = registry
        .find(
            &server(format!("\"{}\"", tools.join("My Tools/srv").display())),
            &tools,
            &tools,
        )
        .unwrap();
    assert_eq!(by_path.program, tools.join("My Tools/srv"));
    let missing = registry.find(&server("nowhere -x".into()), &tools, &tools).unwrap_err();
    assert_eq!((missing.program.as_str(), missing.install), ("nowhere", None));
}

/// Writes executable shell scripts under `dir`, by path relative to it.
fn scripts(dir: &Path, scripts: &[(&str, &str)]) {
    for (name, body) in scripts {
        let path = dir.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }
}

fn with_home(tools: &Path, path: &str, home: &Path) -> Registry {
    let env = vec![
        ("PATH".to_string(), format!("{path}:/usr/bin:/bin")),
        ("HOME".to_string(), home.display().to_string()),
    ];
    Registry::with_tools(&Supervisor::new(), env, tools.to_path_buf())
}

#[test]
fn gopls_is_found_in_the_gopath_go_names_or_in_the_home_folders_go() {
    let dir = tools(&["gopath/bin/gopls", "home/go/bin/gopls"]);
    let gopath = dir.join("gopath").display().to_string();
    scripts(
        &dir,
        &[("path/go", &format!("[ \"$1 $2\" = 'env GOPATH' ] && echo ':{gopath}'"))],
    );
    let with_go = with_home(
        &dir.join("tools"),
        &dir.join("path").display().to_string(),
        &dir.join("home"),
    );
    let found = with_go.find(&Language::Go, &dir, &dir).unwrap();
    assert_eq!(
        (found.program, found.source),
        (dir.join("gopath/bin/gopls"), Source::GoPath)
    );
    let without_go = with_home(&dir.join("tools"), "/nonexistent", &dir.join("home"));
    let found = without_go.find(&Language::Go, &dir, &dir).unwrap();
    assert_eq!(
        (found.program, found.source),
        (dir.join("home/go/bin/gopls"), Source::GoPath)
    );
    let nowhere = with_home(&dir.join("tools"), "/nonexistent", &dir.join("nohome"));
    let missing = nowhere.find(&Language::Go, &dir, &dir).unwrap_err();
    assert_eq!((missing.missing, missing.install), (Some("go"), Some(Install::Gopls)));
}

#[test]
fn rust_analyzer_comes_from_rustup_for_the_projects_toolchain_or_a_working_one_on_the_path() {
    let dir = tools(&["toolchain/bin/rust-analyzer"]);
    let program = dir.join("toolchain/bin/rust-analyzer").display().to_string();
    scripts(
        &dir,
        &[
            (
                "home/.cargo/bin/rustup",
                &format!("[ \"$1 $2\" = 'which rust-analyzer' ] && echo '{program}'"),
            ),
            (
                "proxy/rust-analyzer",
                "echo 'error: rust-analyzer is not installed' >&2\nexit 1",
            ),
            ("real/rust-analyzer", "echo 'rust-analyzer 1.0.0'"),
        ],
    );
    let tools = dir.join("tools");
    let rustup = with_home(&tools, "/nonexistent", &dir.join("home"));
    let found = rustup.find(&Language::Rust, &dir, &dir).unwrap();
    assert_eq!(
        (found.program, found.source),
        (dir.join("toolchain/bin/rust-analyzer"), Source::Rustup)
    );
    let real = with_home(&tools, &dir.join("real").display().to_string(), &dir.join("nohome"));
    let found = real.find(&Language::Rust, &dir, &dir).unwrap();
    assert_eq!(
        (found.program, found.source),
        (dir.join("real/rust-analyzer"), Source::Path)
    );
    let proxy = with_home(&tools, &dir.join("proxy").display().to_string(), &dir.join("nohome"));
    let missing = proxy.find(&Language::Rust, &dir, &dir).unwrap_err();
    assert_eq!(
        missing.install,
        Some(Install::RustAnalyzer),
        "the failing proxy does not count"
    );
}

#[test]
fn typescript_falls_back_to_vtsls_when_the_projects_compiler_does_not_speak_the_protocol() {
    let dir = tools(&["path/node"]);
    scripts(
        &dir,
        &[
            (
                "project/node_modules/.bin/tsc",
                "echo 'error TS5023: Unknown compiler option --lsp' >&2\nexit 1",
            ),
            ("vtsls-path/vtsls", ""),
        ],
    );
    let project = dir.join("project/src");
    fs::create_dir_all(&project).unwrap();
    let tools = dir.join("tools");
    let path = format!("{}:{}", dir.join("path").display(), dir.join("vtsls-path").display());
    let found = with_home(&tools, &path, &dir)
        .find(&Language::TypeScript, &project, &dir)
        .unwrap();
    assert_eq!(
        (found.program, found.source),
        (dir.join("vtsls-path/vtsls"), Source::Path)
    );
    assert_eq!(found.args, ["--stdio"]);
    let node_only = with_home(&tools, &dir.join("path").display().to_string(), &dir);
    let missing = node_only.find(&Language::TypeScript, &project, &dir).unwrap_err();
    assert_eq!(
        (missing.program.as_str(), missing.install, missing.missing),
        ("vtsls", Some(VTSLS), None)
    );
    scripts(&tools, &[("node_modules/.bin/vtsls", "")]);
    let found = node_only.find(&Language::TypeScript, &project, &dir).unwrap();
    assert_eq!(
        (found.program, found.source),
        (tools.join("node_modules/.bin/vtsls"), Source::Tools)
    );
}

#[test]
fn clangd_from_usr_bin_only_counts_through_the_selected_developer_tools() {
    let tools = tools(&[]);
    let registry = with_home(&tools, "/nonexistent", &tools);
    match registry.find(&Language::C, &tools, &tools) {
        Ok(found) => {
            assert_eq!(found.source, Source::Xcode);
            assert!(!found.program.starts_with("/usr/bin"), "{}", found.program.display());
        }
        Err(missing) => assert_eq!(missing.hint, Some("xcode-select --install")),
    }
    scripts(&tools, &[("path/clangd", "")]);
    let own = with_home(&tools, &tools.join("path").display().to_string(), &tools);
    let found = own.find(&Language::C, &tools, &tools).unwrap();
    assert_eq!((found.program, found.source), (tools.join("path/clangd"), Source::Path));
}

#[test]
fn csharp_ls_is_found_where_dotnet_installs_tools_without_it_on_the_path() {
    let dir = tools(&[]);
    let registry = with_home(&dir, "/nonexistent", &dir);
    let missing = registry.find(&Language::CSharp, &dir, &dir).unwrap_err();
    assert_eq!(missing.hint, Some("dotnet tool install --global csharp-ls"));
    scripts(&dir, &[(".dotnet/tools/csharp-ls", "")]);
    let found = registry.find(&Language::CSharp, &dir, &dir).unwrap();
    assert_eq!(found.program, dir.join(".dotnet/tools/csharp-ls"));
}

#[test]
fn csharp_ls_is_told_where_homebrews_dotnet_keeps_the_runtime() {
    let dir = tools(&["Cellar/dotnet/libexec/host/fxr/11.0.0/libhostfxr.dylib"]);
    scripts(&dir, &[("Cellar/dotnet/bin/dotnet", "")]);
    fs::create_dir_all(dir.join("bin")).unwrap();
    std::os::unix::fs::symlink(dir.join("Cellar/dotnet/bin/dotnet"), dir.join("bin/dotnet")).unwrap();
    let registry = with_home(&dir, &dir.join("bin").display().to_string(), &dir);
    let launch = Registry::launch(Language::CSharp, dir.join("csharp-ls"), &[], Source::Path);
    let env = registry.config(&launch, &dir).env;
    let root = env
        .iter()
        .find(|(k, _)| k == "DOTNET_ROOT")
        .map(|(_, v)| PathBuf::from(v));
    assert_eq!(root, Some(fs::canonicalize(dir.join("Cellar/dotnet/libexec")).unwrap()));
}

#[test]
fn servers_start_with_the_settings_they_need_to_do_their_work() {
    let tools = tools(&[]);
    let registry = registry(&tools, "/nonexistent");
    let config = |language: Language| {
        let launch = Registry::launch(language, PathBuf::from("/x/server"), &["--stdio"], Source::Path);
        registry.config(&launch, &tools)
    };
    let go = config(Language::Go);
    assert_eq!(go.settings["gopls"]["semanticTokens"], true);
    assert_eq!(go.initialization_options.unwrap()["hints"]["parameterNames"], true);
    let typescript = config(Language::TypeScript).settings;
    assert_eq!(
        typescript["typescript"]["inlayHints"]["parameterNames"]["enabled"],
        "literals"
    );
    assert_eq!(typescript["javascript"]["inlayHints"]["variableTypes"]["enabled"], true);
    let rust = config(Language::Rust);
    assert_eq!(rust.settings["rust-analyzer"]["cachePriming"]["enable"], false);
    assert_eq!(rust.args, ["--stdio"]);
    let css = config(Language::Css);
    assert_eq!(css.initialization_options.unwrap()["provideFormatter"], true);
    assert_eq!(css.settings["less"]["validate"], true);
    let json = config(Language::Json);
    assert_eq!(json.initialization_options.unwrap()["provideFormatter"], true);
    assert_eq!(json.settings["json"]["validate"]["enable"], true);
    assert_eq!(config(Language::Yaml).settings["yaml"]["schemaStore"]["enable"], false);
    let lua = config(Language::Lua).settings;
    assert_eq!(
        (
            &lua["Lua"]["semantic"]["keyword"],
            &lua["Lua"]["completion"]["callSnippet"],
            &lua["Lua"]["hint"]["enable"]
        ),
        (&json!(true), &json!("Replace"), &json!(true))
    );
    let python = config(Language::Python);
    assert_eq!((python.settings, python.initialization_options), (Value::Null, None));
    let php = config(Language::Php).initialization_options.unwrap();
    assert!(php["storagePath"].as_str().unwrap().ends_with("/intelephense"), "{php}");
    let java = config(Language::Java);
    assert_eq!(java.args[..2], ["--stdio", "-data"]);
    assert!(java.args[2].contains("/jdtls/"), "{:?}", java.args);
    assert_eq!(java.settings["java"]["signatureHelp"]["enabled"], true);
    let java = java.initialization_options.unwrap();
    assert_eq!(java["settings"]["java"]["signatureHelp"]["enabled"], true);
    assert_eq!(registry.tools(), tools);
}
