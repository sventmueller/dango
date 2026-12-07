//! Debugging one test (B27, C31, F27): the launch configuration for a test of a test adapter, with the runtime,
//! folder and environment of a normal run. A Rust test program is built in the profile `ide-debug` into a folder of its
//! own, as programs are; Go runs in Delve's test mode, pytest as a module through debugpy, Vitest and Jest through
//! js-debug with the runner's resolved entry.

use std::path::{Path, PathBuf};

use ide_net::Cancel;
use serde_json::{Map, Value, json};

use super::{BUILD_TIMEOUT, Cargo, CurrentError, build_env, compiler_errors, rust_formatters};
use crate::adapter::AdapterKind;
use crate::discover::Adapters;
use crate::launch::LaunchConfig;
use crate::types::Request;
use ide_process::tool::{self, Helper};

/// What a test needs to run under a debugger.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TestProgram {
    /// A Rust test program: `cargo` with `build` in `cwd` names it in its JSON; it runs with `args`. `target` is the
    /// test program's name, such as the crate's or an integration test's.
    Native {
        /// Cargo's arguments that build the test programs.
        build: Vec<String>,
        /// Where Cargo runs.
        cwd: PathBuf,
        /// The test program's name.
        target: String,
        /// The test program's arguments, such as the test's name with `--exact`.
        args: Vec<String>,
    },
    /// A Go package's folder in Delve's test mode with `args`.
    Go {
        /// The package's folder.
        package: PathBuf,
        /// The test binary's arguments.
        args: Vec<String>,
    },
    /// A Python module with `args` in `cwd`.
    PythonModule {
        /// The module, such as `pytest`.
        module: String,
        /// Its arguments.
        args: Vec<String>,
        /// Where it runs.
        cwd: PathBuf,
    },
    /// A Node program with `args` in `cwd`.
    Node {
        /// The program.
        program: PathBuf,
        /// Its arguments.
        args: Vec<String>,
        /// Where it runs.
        cwd: PathBuf,
    },
}

/// The launch configuration named `name` for `test` in the trusted project at `root`; builds a Rust test program
/// first, so it blocks, and `line` hears the build. Call it off the main thread.
pub fn test_program(
    adapters: &Adapters,
    trusted: bool,
    name: &str,
    test: &TestProgram,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<LaunchConfig, CurrentError> {
    if !trusted {
        return Err(CurrentError::Untrusted);
    }
    let (kind, arguments) = match test {
        TestProgram::Native {
            build,
            cwd,
            target,
            args,
        } => (
            AdapterKind::Lldb,
            native(adapters, build, cwd, target, args, cancel, line)?,
        ),
        TestProgram::Go { package, args } => (
            AdapterKind::Go,
            object(json!({"mode": "test", "program": package, "cwd": package, "args": args})),
        ),
        // A test runner such as pytest exits with SystemExit(1) after a failed test, where debugpy stops by default.
        TestProgram::PythonModule { module, args, cwd } => (
            AdapterKind::Python,
            object(
                json!({"module": module, "args": args, "cwd": cwd, "console": "internalConsole", "justMyCode": false,
                          "breakOnSystemExit": []}),
            ),
        ),
        TestProgram::Node { program, args, cwd } => (
            AdapterKind::JsDebug,
            object(json!({"program": program, "args": args, "cwd": cwd, "console": "internalConsole"})),
        ),
    };
    Ok(LaunchConfig {
        name: name.to_string(),
        kind,
        request: Request::Launch,
        arguments,
        process_pick: false,
    })
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

fn native(
    adapters: &Adapters,
    build: &[String],
    cwd: &Path,
    target: &str,
    args: &[String],
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<Map<String, Value>, CurrentError> {
    let program = tool::which("cargo", adapters.path()).ok_or(CurrentError::Missing("cargo"))?;
    let env = build_env(adapters);
    let helper = Helper {
        supervisor: adapters.supervisor(),
        env: &env,
        timeout: BUILD_TIMEOUT,
        cancel: Some(cancel),
    };
    let cargo = Cargo::Here {
        program: &program,
        helper: &helper,
    };
    let mut arguments = native_with(&cargo, build, cwd, target, args, line)?;
    if let Some(commands) = rust_formatters(&helper, cwd) {
        arguments.insert("initCommands".into(), json!(commands));
    }
    Ok(arguments)
}

/// Builds the test programs with `cargo` where it runs and returns the configuration's arguments for `target`.
pub(crate) fn native_with(
    cargo: &Cargo<'_>,
    build: &[String],
    cwd: &Path,
    target: &str,
    args: &[String],
    line: &mut dyn FnMut(&str),
) -> Result<Map<String, Value>, CurrentError> {
    let build: Vec<&str> = build.iter().map(String::as_str).collect();
    let output = cargo.run(&build, cwd, line).map_err(super::stopped)?;
    if !output.succeeded() {
        if output.ending == ide_process::Ending::Code(127) {
            return Err(CurrentError::Missing("cargo"));
        }
        let errors = compiler_errors(&output.stdout);
        return Err(CurrentError::Build(if errors.is_empty() {
            output.stderr
        } else {
            errors
        }));
    }
    let program = test_executable(&output.stdout, target).ok_or(CurrentError::NoProgram)?;
    Ok(object(json!({"program": program, "cwd": cwd, "args": args})))
}

/// The test program of `target` among the artifacts in Cargo's JSON `stdout`; any test program without one.
fn test_executable(stdout: &str, target: &str) -> Option<PathBuf> {
    let artifacts: Vec<Value> = stdout
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|m| m.get("reason").and_then(Value::as_str) == Some("compiler-artifact"))
        .filter(|m| m["profile"]["test"].as_bool() == Some(true))
        .collect();
    let named = |m: &&Value| target.is_empty() || m["target"]["name"].as_str() == Some(target);
    artifacts
        .iter()
        .filter(named)
        .chain(artifacts.iter())
        .find_map(|m| m.get("executable").and_then(Value::as_str).map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};

    use ide_net::Cancel;
    use ide_process::Supervisor;
    use serde_json::json;

    use super::{TestProgram, test_executable, test_program};
    use crate::adapter::AdapterKind;
    use crate::current::CurrentError;
    use crate::discover::Adapters;
    use crate::launch::LaunchConfig;
    use crate::stub_tests::{env, folder, printed, script};
    use crate::types::Request;

    fn adapters(bin: &Path) -> Adapters {
        Adapters::with_tools(&Supervisor::new(), env(bin, &[]), PathBuf::from("/none"))
    }

    fn launched(test: &TestProgram) -> Result<LaunchConfig, CurrentError> {
        let dir = folder("dap-test-program");
        test_program(
            &adapters(&dir.join("bin")),
            true,
            "one test",
            test,
            &Cancel::new(),
            &mut |_| {},
        )
    }

    fn native(cwd: &Path, target: &str) -> TestProgram {
        TestProgram::Native {
            build: ["test", "--no-run", "--message-format=json"].map(String::from).to_vec(),
            cwd: cwd.to_path_buf(),
            target: target.to_string(),
            args: ["parse::reads", "--exact"].map(String::from).to_vec(),
        }
    }

    fn artifact(name: &str, executable: &Path) -> String {
        json!({"reason": "compiler-artifact", "target": {"name": name}, "profile": {"test": true}, "executable": executable})
            .to_string()
    }

    /// `cargo` in `bin` that logs its arguments and environment, prints `stdout`, `stderr` and exits with `code`.
    fn cargo(bin: &Path, stdout: &str, stderr: &str, code: i32) -> PathBuf {
        let log = bin.join("cargo.log");
        let body = format!(
            "echo \"$* | $CARGO_PROFILE_IDE_DEBUG_INHERITS $CARGO_PROFILE_IDE_DEBUG_DEBUG\" >> '{log}'\n\
             echo '{stderr}' >&2\n{stdout}exit {code}\n",
            log = log.display(),
            stdout = printed(stdout),
        );
        script(&bin.join("cargo"), &body);
        log
    }

    #[test]
    fn nothing_runs_in_a_folder_the_user_does_not_trust() {
        let test = TestProgram::Go {
            package: PathBuf::from("/p/pkg"),
            args: Vec::new(),
        };
        let dir = folder("dap-test-untrusted");
        let result = test_program(&adapters(&dir), false, "t", &test, &Cancel::new(), &mut |_| {});
        assert_eq!(result, Err(CurrentError::Untrusted));
    }

    #[test]
    fn go_python_and_node_tests_launch_in_their_debuggers_without_a_build() {
        let args = vec!["-test.run".to_string(), "^TestOne$".to_string()];
        let go = launched(&TestProgram::Go {
            package: PathBuf::from("/p/pkg"),
            args: args.clone(),
        })
        .unwrap();
        assert_eq!(
            (go.name.as_str(), go.kind, go.request, go.process_pick),
            ("one test", AdapterKind::Go, Request::Launch, false)
        );
        assert_eq!(
            json!(go.arguments),
            json!({"mode": "test", "program": "/p/pkg", "cwd": "/p/pkg", "args": args})
        );

        let python = launched(&TestProgram::PythonModule {
            module: "pytest".into(),
            args: vec!["tests/test_a.py::test_one".into()],
            cwd: PathBuf::from("/p"),
        })
        .unwrap();
        assert_eq!(python.kind, AdapterKind::Python);
        assert_eq!(
            json!(python.arguments),
            json!({"module": "pytest", "args": ["tests/test_a.py::test_one"], "cwd": "/p",
                   "console": "internalConsole", "justMyCode": false, "breakOnSystemExit": []})
        );

        let node = launched(&TestProgram::Node {
            program: PathBuf::from("/p/node_modules/vitest/vitest.mjs"),
            args: vec!["run".into(), "a.test.ts".into()],
            cwd: PathBuf::from("/p"),
        })
        .unwrap();
        assert_eq!(node.kind, AdapterKind::JsDebug);
        assert_eq!(
            json!(node.arguments),
            json!({"program": "/p/node_modules/vitest/vitest.mjs", "args": ["run", "a.test.ts"], "cwd": "/p",
                   "console": "internalConsole"})
        );
    }

    #[test]
    fn a_rust_test_is_built_in_the_debug_profile_and_launched_with_its_arguments_and_the_formatters() {
        let dir = folder("dap-test-native");
        let bin = dir.join("bin");
        let program = dir.join("target/ide-debug/deps/api-2");
        let log = cargo(&bin, &artifact("api", &program), "   Compiling app", 0);
        let sysroot = dir.join("toolchain");
        let etc = sysroot.join("lib/rustlib/etc");
        std::fs::create_dir_all(&etc).unwrap();
        std::fs::write(etc.join("lldb_lookup.py"), "").unwrap();
        script(&bin.join("rustc"), &printed(&sysroot.display().to_string()));
        let mut heard = Vec::new();
        let config = test_program(
            &adapters(&bin),
            true,
            "api test",
            &native(dir.path(), "api"),
            &Cancel::new(),
            &mut |line| heard.push(line.to_string()),
        )
        .unwrap();

        assert_eq!((config.kind, config.request), (AdapterKind::Lldb, Request::Launch));
        assert_eq!(config.arguments["program"], json!(program));
        assert_eq!(config.arguments["cwd"], json!(dir.path()));
        assert_eq!(config.arguments["args"], json!(["parse::reads", "--exact"]));
        assert_eq!(
            config.arguments["initCommands"],
            json!([format!(
                "command script import \"{}\"",
                etc.join("lldb_lookup.py").display()
            )])
        );
        assert_eq!(heard, ["   Compiling app"]);
        assert_eq!(
            std::fs::read_to_string(log).unwrap(),
            "test --no-run --message-format=json | dev true\n"
        );
    }

    #[test]
    fn a_failed_rust_build_says_why_and_a_missing_cargo_or_program_is_named() {
        let dir = folder("dap-test-native-fails");
        let bin = dir.join("bin");
        let run = || launched_in(&bin, dir.path());

        let error =
            json!({"reason": "compiler-message", "message": {"level": "error", "rendered": "error[E0425]: x\n"}});
        cargo(&bin, &error.to_string(), "progress", 101);
        assert_eq!(run(), Err(CurrentError::Build("error[E0425]: x\n".into())));

        cargo(&bin, "", "error: no such test target", 101);
        assert_eq!(run(), Err(CurrentError::Build("error: no such test target\n".into())));

        cargo(&bin, "", "", 127);
        assert_eq!(run(), Err(CurrentError::Missing("cargo")));

        cargo(&bin, "{\"reason\":\"build-finished\"}", "", 0);
        assert_eq!(run(), Err(CurrentError::NoProgram));

        let empty = folder("dap-test-no-cargo");
        assert_eq!(launched_in(&empty, dir.path()), Err(CurrentError::Missing("cargo")));
    }

    fn launched_in(bin: &Path, cwd: &Path) -> Result<LaunchConfig, CurrentError> {
        test_program(
            &adapters(bin),
            true,
            "t",
            &native(cwd, "api"),
            &Cancel::new(),
            &mut |_| {},
        )
    }

    #[test]
    fn the_test_program_of_the_named_target_is_taken() {
        let stdout = concat!(
            r#"{"reason":"compiler-artifact","target":{"name":"sample","kind":["lib"]},"profile":{"test":true},"executable":"/t/sample-1"}"#,
            "\n",
            r#"{"reason":"compiler-artifact","target":{"name":"api","kind":["test"]},"profile":{"test":true},"executable":"/t/api-2"}"#,
            "\n",
            r#"{"reason":"build-finished","success":true}"#,
        );
        assert_eq!(
            test_executable(stdout, "api").as_deref(),
            Some(std::path::Path::new("/t/api-2"))
        );
        assert_eq!(
            test_executable(stdout, "sample").as_deref(),
            Some(std::path::Path::new("/t/sample-1"))
        );
        assert_eq!(
            test_executable(stdout, "").as_deref(),
            Some(std::path::Path::new("/t/sample-1"))
        );
    }
}
