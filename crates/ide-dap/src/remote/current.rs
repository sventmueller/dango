//! Starting a session in a remote workspace: the configuration of the file in the editor with the paths there, a
//! Rust program built by Cargo there, the adapter there, and the processes there to attach to.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_net::Cancel;
use serde_json::{Map, json};

use super::{LOOK_TIMEOUT, find};
use crate::adapter::{Adapter, AdapterKind};
use crate::current::{Cargo, CurrentError, TestProgram, native_with, resolve_cargo_with, rust_with, test_program};
use crate::discover::Adapters;
use crate::launch::LaunchConfig;
use crate::prepare::StartError;
use crate::processes::Process;
use crate::there::scripts::{self, quote};
use crate::there::{self, There};
use crate::types::Request;

/// A launch configuration for `file` of the copy at `root`, a document of the editor's `language`, run on the server
/// `there` once the user let the workspace run programs there (`runs_there`, E209): Go through its package and Node
/// and Python through the file, each with its path there, and Rust after Cargo built it there. Blocks while Cargo
/// runs, so call it off the main thread.
#[expect(
    clippy::too_many_arguments,
    reason = "each is one thing the configuration is made of"
)]
pub fn current_program_there(
    adapters: &Adapters,
    there: &Arc<dyn There>,
    runs_there: bool,
    root: &Path,
    file: &Path,
    language: &str,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<LaunchConfig, CurrentError> {
    if !runs_there {
        return Err(CurrentError::Untrusted);
    }
    let kind = AdapterKind::for_language(language).ok_or_else(|| CurrentError::Unsupported(language.to_string()))?;
    let file_there = there.there(file).ok_or(CurrentError::NoProgram)?;
    let folder = find::clean(&there.there(root).ok_or(CurrentError::NoProgram)?);
    let dir = file_there.parent().unwrap_or(&folder).to_path_buf();
    let name = file
        .file_name()
        .map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
    let mut arguments = Map::new();
    match (kind, language) {
        (AdapterKind::Lldb, "rust") => {
            let source = std::fs::read_to_string(file).unwrap_or_default();
            let cargo = Cargo::There {
                adapters,
                there: there.as_ref(),
                cancel,
            };
            let (mut config, manifest_dir) = rust_with(&cargo, &file_there, &source, line)?;
            if let Some(commands) = formatters_there(adapters, there.as_ref(), &manifest_dir, cancel) {
                config.arguments.insert("initCommands".into(), json!(commands));
            }
            return Ok(config);
        }
        (AdapterKind::Go, _) => {
            let test = name.ends_with("_test.go");
            arguments.insert("mode".into(), json!(if test { "test" } else { "debug" }));
            arguments.insert("program".into(), json!(dir));
            arguments.insert("cwd".into(), json!(dir));
        }
        (AdapterKind::JsDebug, _) => {
            arguments.insert("program".into(), json!(file_there));
            arguments.insert("cwd".into(), json!(folder));
        }
        (AdapterKind::Python, _) => {
            arguments.insert("program".into(), json!(file_there));
            arguments.insert("cwd".into(), json!(folder));
        }
        _ => return Err(CurrentError::Unsupported(language.to_string())),
    }
    Ok(LaunchConfig {
        name,
        kind,
        request: Request::Launch,
        arguments,
        process_pick: false,
    })
}

/// The launch configuration named `name` for `test`, a test of the copy whose paths are the copy's, run on the
/// server `there` once the user let the workspace run programs there; a Rust test program is built by Cargo there.
/// Blocks while Cargo runs, so call it off the main thread.
pub fn test_program_there(
    adapters: &Adapters,
    there: &Arc<dyn There>,
    runs_there: bool,
    name: &str,
    test: &TestProgram,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<LaunchConfig, CurrentError> {
    if !runs_there {
        return Err(CurrentError::Untrusted);
    }
    let map = |path: &Path| there.there(path).ok_or(CurrentError::NoProgram);
    let mapped = match test {
        TestProgram::Native {
            build,
            cwd,
            target,
            args,
        } => {
            let cwd = map(cwd)?;
            let cargo = Cargo::There {
                adapters,
                there: there.as_ref(),
                cancel,
            };
            let mut arguments = native_with(&cargo, build, &cwd, target, args, line)?;
            if let Some(commands) = formatters_there(adapters, there.as_ref(), &cwd, cancel) {
                arguments.insert("initCommands".into(), json!(commands));
            }
            return Ok(LaunchConfig {
                name: name.to_string(),
                kind: AdapterKind::Lldb,
                request: Request::Launch,
                arguments,
                process_pick: false,
            });
        }
        TestProgram::Go { package, args } => TestProgram::Go {
            package: map(package)?,
            args: args.clone(),
        },
        TestProgram::PythonModule { module, args, cwd } => TestProgram::PythonModule {
            module: module.clone(),
            args: args.clone(),
            cwd: map(cwd)?,
        },
        TestProgram::Node { program, args, cwd } => TestProgram::Node {
            program: map(program)?,
            args: args.clone(),
            cwd: map(cwd)?,
        },
    };
    // Without a build, the configuration only names the paths there; nothing runs on this Mac.
    test_program(adapters, true, name, &mapped, cancel, line)
}

/// What `prepare` does for a session of the copy at `root` whose adapter runs on the server `there`: builds what the
/// configuration asks Cargo for there, finds the adapter there, copying js-debug there when it lacks it, and fills
/// in what the configuration leaves out, with the paths there. Blocks, so call it off the main thread.
pub fn prepare_there(
    adapters: &Adapters,
    there: &Arc<dyn There>,
    runs_there: bool,
    root: &Path,
    mut config: LaunchConfig,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<(Adapter, LaunchConfig), StartError> {
    if !runs_there {
        return Err(StartError::Untrusted);
    }
    if config.process_pick {
        return Err(StartError::NeedsProcess);
    }
    let folder = PathBuf::from(find::folder(there.as_ref(), root)?);
    if config.kind == AdapterKind::Lldb && config.request == Request::Launch {
        let cargo = Cargo::There {
            adapters,
            there: there.as_ref(),
            cancel,
        };
        resolve_cargo_with(&cargo, &folder, &mut config.arguments, line).map_err(StartError::Build)?;
    }
    let found = adapters.find_there(config.kind, root, there, cancel)?;
    fill_in(&mut config, &folder, found.python.as_deref());
    Ok((found.adapter, config))
}

/// The settings each adapter needs there and a configuration may leave out; a program there writes into the
/// adapter's console, as no terminal tab here would run it there.
fn fill_in(config: &mut LaunchConfig, folder: &Path, python: Option<&str>) {
    let launch = config.request == Request::Launch;
    let arguments = &mut config.arguments;
    if launch {
        arguments.entry("cwd").or_insert(json!(folder));
    }
    match config.kind {
        AdapterKind::Go if launch => {
            // Delve builds in its own working folder, which there is the workspace's, not the program's module.
            if let Some(cwd) = arguments.get("cwd").cloned() {
                arguments.entry("dlvCwd").or_insert(cwd);
            }
            crate::prepare::keep_paths(arguments);
        }
        AdapterKind::Lldb if launch => {
            // Turning off address randomization needs `personality`, which containers and hardened servers forbid;
            // lldb-vscode before LLVM 18 ignores `disableASLR` and reads only the target setting.
            if *arguments.entry("disableASLR").or_insert(json!(false)) == json!(false) {
                let commands = arguments.entry("initCommands").or_insert(json!([]));
                if let Some(commands) = commands.as_array_mut() {
                    commands.push(json!("settings set target.disable-aslr false"));
                }
            }
        }
        AdapterKind::JsDebug => {
            arguments.insert("console".into(), json!("internalConsole"));
        }
        AdapterKind::Python => {
            if let Some(python) = python {
                arguments.entry("python").or_insert(json!(python));
            }
            arguments.insert("console".into(), json!("internalConsole"));
        }
        _ => {}
    }
}

/// The commands that load the LLDB formatters of the Rust toolchain there for Rust's types.
fn formatters_there(adapters: &Adapters, there: &dyn There, dir: &Path, cancel: &Cancel) -> Option<Vec<String>> {
    let mut script = scripts::prelude(there.tools().as_deref());
    script.push_str(&format!(
        concat!(
            "cd {} 2>/dev/null\n",
            "e=\"$(rustc --print sysroot 2>/dev/null)/lib/rustlib/etc\"\n",
            "[ -f \"$e/lldb_lookup.py\" ]&&printf 'lookup=%s\\n' \"$e/lldb_lookup.py\"\n",
            "[ -f \"$e/lldb_commands\" ]&&printf 'commands=%s\\n' \"$e/lldb_commands\"\n",
            "exit 0\n",
        ),
        quote(&dir.to_string_lossy())
    ));
    let output = super::run(adapters, there, &script, LOOK_TIMEOUT, Some(cancel), &mut |_| {}).ok()?;
    let found = there::values(&output.stdout);
    let lookup = there::value(&found, "lookup")?;
    let mut commands = vec![format!("command script import \"{lookup}\"")];
    if let Some(registration) = there::value(&found, "commands") {
        commands.push(format!("command source -s 0 \"{registration}\""));
    }
    Some(commands)
}

/// The user's processes on the server `there`, newest first, to attach to; blocks while `ps` runs there.
pub fn processes_there(adapters: &Adapters, there: &dyn There) -> std::io::Result<Vec<Process>> {
    let output = super::run(adapters, there, scripts::PROCESSES, LOOK_TIMEOUT, None, &mut |_| {})
        .map_err(|error| std::io::Error::other(format!("{error:?}")))?;
    let mut parts = output.stdout.split("\n--\n");
    let (Some(uid), Some(names), Some(commands)) = (parts.next(), parts.next(), parts.next()) else {
        return Err(std::io::Error::other(output.stderr));
    };
    let uid = uid.trim().parse().map_err(std::io::Error::other)?;
    Ok(crate::processes::parse(names, commands, uid, 0))
}

#[cfg(test)]
mod tests {
    use std::process::{Command, Stdio};

    use ide_core::testing::scratch;
    use ide_process::Supervisor;

    use super::*;

    /// A server whose folder `/srv/p` stands for the copy `/copy`, and whose shell is `/bin/sh` of this Mac, running
    /// `script` in place of the one asked for when given.
    struct Fake {
        copy: PathBuf,
        folder: PathBuf,
        tools: Option<PathBuf>,
        script: Option<&'static str>,
    }

    impl Fake {
        fn plain() -> Arc<dyn There> {
            Arc::new(Fake {
                copy: PathBuf::from("/copy"),
                folder: PathBuf::from("/srv/p"),
                tools: None,
                script: None,
            })
        }
    }

    impl There for Fake {
        fn there(&self, path: &Path) -> Option<PathBuf> {
            Some(self.folder.join(path.strip_prefix(&self.copy).ok()?))
        }

        fn here(&self, path: &Path) -> Option<PathBuf> {
            Some(self.copy.join(path.strip_prefix(&self.folder).ok()?))
        }

        fn shell(&self, script: &str) -> Command {
            let mut command = Command::new("/bin/sh");
            command
                .args(["-c", self.script.unwrap_or(script)])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            command
        }

        fn dial(&self, socket: &str) -> Command {
            let mut command = Command::new("/usr/bin/nc");
            command.args(["-U", socket]);
            command
        }

        fn tools(&self) -> Option<String> {
            self.tools.as_ref().map(|t| quote(&t.to_string_lossy()))
        }
    }

    fn adapters() -> Adapters {
        Adapters::with_tools(&Supervisor::new(), Vec::new(), PathBuf::from("/none"))
    }

    /// Adapters whose server finds only the system's programs and the tools folder there.
    fn restricted(home: &Path) -> Adapters {
        std::fs::create_dir_all(home).unwrap();
        let env = vec![
            ("PATH".to_string(), "/usr/bin:/bin".to_string()),
            ("SHELL".to_string(), "/usr/bin/false".to_string()),
            ("HOME".to_string(), home.display().to_string()),
        ];
        Adapters::with_tools(&Supervisor::new(), env, PathBuf::from("/none"))
    }

    fn executable(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
        std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn program(language: &str, file: &str, runs_there: bool) -> Result<LaunchConfig, CurrentError> {
        current_program_there(
            &adapters(),
            &Fake::plain(),
            runs_there,
            Path::new("/copy/"),
            Path::new(file),
            language,
            &Cancel::new(),
            &mut |_| {},
        )
    }

    #[test]
    fn a_go_file_runs_its_package_there_in_test_mode_for_a_test_file() {
        let main = program("go", "/copy/cmd/main.go", true).unwrap();
        assert_eq!(main.name, "main.go");
        assert_eq!(main.kind, AdapterKind::Go);
        assert_eq!(main.request, Request::Launch);
        assert!(!main.process_pick);
        assert_eq!(main.arguments["mode"], json!("debug"));
        assert_eq!(main.arguments["program"], json!("/srv/p/cmd"));
        assert_eq!(main.arguments["cwd"], json!("/srv/p/cmd"));
        let test = program("go", "/copy/cmd/main_test.go", true).unwrap();
        assert_eq!(test.arguments["mode"], json!("test"));
    }

    #[test]
    fn node_and_python_files_run_by_their_path_there_in_the_folder_there() {
        let node = program("typescript", "/copy/web/app.ts", true).unwrap();
        assert_eq!(node.kind, AdapterKind::JsDebug);
        assert_eq!(node.arguments["program"], json!("/srv/p/web/app.ts"));
        assert_eq!(node.arguments["cwd"], json!("/srv/p"));
        let python = program("python", "/copy/tool.py", true).unwrap();
        assert_eq!(python.kind, AdapterKind::Python);
        assert_eq!(python.arguments["program"], json!("/srv/p/tool.py"));
        assert_eq!(python.arguments["cwd"], json!("/srv/p"));
    }

    #[test]
    fn a_program_there_needs_the_users_leave_a_known_language_and_a_file_of_the_copy() {
        assert_eq!(program("go", "/copy/main.go", false), Err(CurrentError::Untrusted));
        assert_eq!(
            program("cobol", "/copy/main.cob", true),
            Err(CurrentError::Unsupported("cobol".into()))
        );
        assert_eq!(
            program("c", "/copy/main.c", true),
            Err(CurrentError::Unsupported("c".into())),
            "only Rust is built there among the native languages"
        );
        assert_eq!(program("go", "/elsewhere/main.go", true), Err(CurrentError::NoProgram));
    }

    fn test_there(test: &TestProgram, runs_there: bool) -> Result<LaunchConfig, CurrentError> {
        test_program_there(
            &adapters(),
            &Fake::plain(),
            runs_there,
            "t",
            test,
            &Cancel::new(),
            &mut |_| {},
        )
    }

    #[test]
    fn a_test_there_names_the_paths_there() {
        let go = test_there(
            &TestProgram::Go {
                package: "/copy/pkg".into(),
                args: vec!["-test.run".into()],
            },
            true,
        )
        .unwrap();
        assert_eq!(go.name, "t");
        assert_eq!(go.kind, AdapterKind::Go);
        assert_eq!(go.arguments["program"], json!("/srv/p/pkg"));
        assert_eq!(go.arguments["args"], json!(["-test.run"]));
        let python = test_there(
            &TestProgram::PythonModule {
                module: "pytest".into(),
                args: vec![],
                cwd: "/copy/py".into(),
            },
            true,
        )
        .unwrap();
        assert_eq!(python.arguments["module"], json!("pytest"));
        assert_eq!(python.arguments["cwd"], json!("/srv/p/py"));
        let node = test_there(
            &TestProgram::Node {
                program: "/copy/node_modules/vitest/vitest.mjs".into(),
                args: vec![],
                cwd: "/copy".into(),
            },
            true,
        )
        .unwrap();
        assert_eq!(node.kind, AdapterKind::JsDebug);
        assert_eq!(
            node.arguments["program"],
            json!("/srv/p/node_modules/vitest/vitest.mjs")
        );
        assert_eq!(node.arguments["cwd"], json!("/srv/p/"));
    }

    #[test]
    fn a_test_there_needs_the_users_leave_and_paths_of_the_copy() {
        let go = TestProgram::Go {
            package: "/copy/pkg".into(),
            args: vec![],
        };
        assert_eq!(test_there(&go, false), Err(CurrentError::Untrusted));
        let outside = TestProgram::Node {
            program: "/elsewhere/a.js".into(),
            args: vec![],
            cwd: "/copy".into(),
        };
        assert_eq!(test_there(&outside, true), Err(CurrentError::NoProgram));
        let native = TestProgram::Native {
            build: vec!["test".into()],
            cwd: "/elsewhere".into(),
            target: "a".into(),
            args: vec![],
        };
        assert_eq!(test_there(&native, true), Err(CurrentError::NoProgram));
    }

    #[test]
    fn prepare_there_refuses_before_the_users_leave_a_picked_process_and_a_known_folder() {
        let prepare = |runs_there: bool, root: &str, config: LaunchConfig| {
            prepare_there(
                &adapters(),
                &Fake::plain(),
                runs_there,
                Path::new(root),
                config,
                &Cancel::new(),
                &mut |_| {},
            )
        };
        let go = launch(AdapterKind::Go, json!({}));
        assert!(matches!(
            prepare(false, "/copy", go.clone()),
            Err(StartError::Untrusted)
        ));
        let picking = LaunchConfig {
            process_pick: true,
            ..go.clone()
        };
        assert!(matches!(prepare(true, "/copy", picking), Err(StartError::NeedsProcess)));
        assert!(matches!(prepare(true, "/elsewhere", go), Err(StartError::Io(_))));
    }

    fn server(name: &str) -> (ide_core::testing::Scratch, Arc<dyn There>) {
        let dir = scratch(name);
        for part in ["copy", "there", "tools/bin"] {
            std::fs::create_dir_all(dir.join(part)).unwrap();
        }
        let there: Arc<dyn There> = Arc::new(Fake {
            copy: dir.join("copy"),
            folder: dir.join("there"),
            tools: Some(dir.join("tools")),
            script: None,
        });
        (dir, there)
    }

    #[test]
    fn prepare_there_finds_the_adapter_there_and_fills_in_the_folder_there() {
        let (dir, there) = server("dap-there-prepare");
        executable(&dir.join("tools/bin/dlv"), "#!/bin/sh\n");
        executable(
            &dir.join("there/.venv/bin/python"),
            "#!/bin/sh\n[ \"$1\" = -c ]&&exit 0\nexit 1\n",
        );
        let adapters = restricted(&dir.join("home"));
        let prepare = |config: LaunchConfig| {
            prepare_there(
                &adapters,
                &there,
                true,
                &dir.join("copy"),
                config,
                &Cancel::new(),
                &mut |_| {},
            )
        };
        let folder = json!(dir.join("there"));
        let (adapter, go) = prepare(launch(AdapterKind::Go, json!({}))).unwrap();
        assert_eq!(adapter.kind, AdapterKind::Go);
        assert_eq!(go.arguments["cwd"], folder);
        assert_eq!(go.arguments["dlvCwd"], folder);
        assert_eq!(go.arguments["buildFlags"], json!("-trimpath=false"));
        let (adapter, python) = prepare(launch(AdapterKind::Python, json!({}))).unwrap();
        assert_eq!(adapter.label, "debugpy");
        assert_eq!(python.arguments["console"], json!("internalConsole"));
        let found = python.arguments["python"].as_str().unwrap();
        assert_eq!(
            Path::new(found).canonicalize().unwrap(),
            dir.join("there/.venv/bin/python").canonicalize().unwrap()
        );
    }

    #[test]
    fn js_debug_and_python_write_into_the_adapters_console_and_an_attach_keeps_its_folder() {
        let mut attach = launch(AdapterKind::JsDebug, json!({}));
        attach.request = Request::Attach;
        fill_in(&mut attach, Path::new("/srv/p"), None);
        assert!(!attach.arguments.contains_key("cwd"));
        assert_eq!(attach.arguments["console"], json!("internalConsole"));
        let mut python = launch(AdapterKind::Python, json!({"python": "/opt/py"}));
        fill_in(&mut python, Path::new("/srv/p"), Some("/usr/bin/python3"));
        assert_eq!(python.arguments["python"], json!("/opt/py"));
        assert_eq!(python.arguments["cwd"], json!("/srv/p"));
        let mut found = launch(AdapterKind::Python, json!({}));
        fill_in(&mut found, Path::new("/srv/p"), Some("/usr/bin/python3"));
        assert_eq!(found.arguments["python"], json!("/usr/bin/python3"));
        let mut lldb_attach = launch(AdapterKind::Lldb, json!({}));
        lldb_attach.request = Request::Attach;
        fill_in(&mut lldb_attach, Path::new("/srv/p"), None);
        assert!(lldb_attach.arguments.is_empty());
    }

    #[test]
    fn the_rust_formatters_there_come_from_the_toolchains_sysroot_there() {
        let (dir, there) = server("dap-there-formatters");
        let adapters = restricted(&dir.join("home"));
        let cancel = Cancel::new();
        assert_eq!(
            formatters_there(&adapters, there.as_ref(), &dir.join("there"), &cancel),
            None,
            "no rustc there"
        );
        let sysroot = dir.join("sysroot");
        let etc = sysroot.join("lib/rustlib/etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("lldb_lookup.py"), "").unwrap();
        executable(
            &dir.join("tools/bin/rustc"),
            &format!("#!/bin/sh\necho '{}'\n", sysroot.display()),
        );
        let lookup = etc.join("lldb_lookup.py");
        assert_eq!(
            formatters_there(&adapters, there.as_ref(), &dir.join("there"), &cancel),
            Some(vec![format!("command script import \"{}\"", lookup.display())])
        );
        std::fs::write(etc.join("lldb_commands"), "").unwrap();
        let commands = formatters_there(&adapters, there.as_ref(), &dir.join("there"), &cancel).unwrap();
        assert_eq!(
            commands[1],
            format!("command source -s 0 \"{}\"", etc.join("lldb_commands").display())
        );
    }

    #[test]
    fn processes_there_fail_on_output_that_is_no_list() {
        let fake = |script| Fake {
            copy: PathBuf::from("/copy"),
            folder: PathBuf::from("/srv/p"),
            tools: None,
            script: Some(script),
        };
        let short = processes_there(&adapters(), &fake("echo nope; echo why >&2")).unwrap_err();
        assert_eq!(short.to_string(), "why\n");
        assert!(processes_there(&adapters(), &fake("printf 'x\\n--\\na\\n--\\nb\\n'")).is_err());
    }

    fn launch(kind: AdapterKind, arguments: serde_json::Value) -> LaunchConfig {
        LaunchConfig {
            name: "p".into(),
            kind,
            request: Request::Launch,
            arguments: arguments.as_object().cloned().unwrap_or_default(),
            process_pick: false,
        }
    }

    #[test]
    fn delve_builds_in_the_programs_folder_and_lldb_keeps_address_randomization_unless_the_configuration_says() {
        let mut go = launch(AdapterKind::Go, json!({"cwd": "/srv/p/cmd"}));
        fill_in(&mut go, Path::new("/srv/p"), None);
        assert_eq!(go.arguments["dlvCwd"], json!("/srv/p/cmd"));
        let mut bare = launch(AdapterKind::Go, json!({}));
        fill_in(&mut bare, Path::new("/srv/p"), None);
        assert_eq!(bare.arguments["dlvCwd"], json!("/srv/p"));
        let mut lldb = launch(AdapterKind::Lldb, json!({}));
        fill_in(&mut lldb, Path::new("/srv/p"), None);
        assert_eq!(lldb.arguments["disableASLR"], json!(false));
        assert_eq!(
            lldb.arguments["initCommands"],
            json!(["settings set target.disable-aslr false"])
        );
        let mut asked = launch(AdapterKind::Lldb, json!({"disableASLR": true}));
        fill_in(&mut asked, Path::new("/srv/p"), None);
        assert_eq!(asked.arguments["disableASLR"], json!(true));
        assert!(!asked.arguments.contains_key("initCommands"));
    }
}
