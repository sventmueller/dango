//! "Debug the current program" without a configuration: Rust through `cargo build --message-format=json` in a profile
//! with full debug information (the binary or the tests the file belongs to), Go through the file's package, Node and
//! Python through the file itself.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use ide_core::diag::report;
use ide_core::explain::Explain;
use ide_net::Cancel;
use serde_json::{Map, Value, json};

use crate::adapter::AdapterKind;
use crate::discover::Adapters;
use crate::launch::LaunchConfig;
use crate::types::Request;
use ide_process::tool::{self, Helper, RunError};

mod tests_program;
pub(crate) use tests_program::native_with;
pub use tests_program::{TestProgram, test_program};

/// How long a build may take.
const BUILD_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// Why the current file cannot be debugged as it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CurrentError {
    /// The folder is not trusted, so nothing in it runs.
    Untrusted,
    /// No debugger knows this language without a configuration.
    Unsupported(String),
    /// A program the build needs is missing from the login shell's PATH, such as `cargo`.
    Missing(&'static str),
    /// The file could not be read: its path, and why in the user's words.
    Unread(PathBuf, String),
    /// The file belongs to no Cargo package.
    NoPackage,
    /// The package has several binaries and the file belongs to none of them; a configuration has to say which.
    WhichBinary(Vec<String>),
    /// The build failed; the compiler's errors, as it wrote them.
    Build(String),
    Cancelled,
    /// The build succeeded but named no program to run.
    NoProgram,
    /// The file belongs to this library package, which has no program and whose file has no tests to run.
    LibraryOnly(String),
}

impl fmt::Display for CurrentError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CurrentError::Untrusted => f.write_str("the folder is not trusted"),
            CurrentError::Unsupported(language) => {
                write!(f, "{language} files cannot be debugged without a configuration")
            }
            CurrentError::Missing(program) => write!(f, "{program} is not installed"),
            CurrentError::Unread(file, why) => write!(f, "{} could not be read: {why}", file.display()),
            CurrentError::NoPackage => f.write_str("the file belongs to no Cargo package"),
            CurrentError::WhichBinary(names) => write!(f, "the package has several binaries: {}", names.join(", ")),
            CurrentError::Build(errors) => write!(f, "the build failed:\n{errors}"),
            CurrentError::Cancelled => f.write_str("the build was cancelled"),
            CurrentError::NoProgram => f.write_str("the build produced no program"),
            CurrentError::LibraryOnly(package) => write!(f, "{package} is a library without a program"),
        }
    }
}

impl std::error::Error for CurrentError {}

/// A launch configuration for `file`, a document of the editor's `language`, in the trusted project at `root`;
/// builds a Rust program first, so it blocks, and `line` hears the build's progress. Call it off the main thread.
pub fn current_program(
    adapters: &Adapters,
    root: &Path,
    trusted: bool,
    file: &Path,
    language: &str,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<LaunchConfig, CurrentError> {
    if !trusted {
        return Err(CurrentError::Untrusted);
    }
    let kind = AdapterKind::for_language(language).ok_or_else(|| CurrentError::Unsupported(language.to_string()))?;
    let name = file
        .file_name()
        .map_or_else(|| file.display().to_string(), |n| n.to_string_lossy().into_owned());
    let dir = file.parent().unwrap_or(root);
    let mut arguments = Map::new();
    match (kind, language) {
        (AdapterKind::Lldb, "rust") => return rust(adapters, file, cancel, line),
        (AdapterKind::Go, _) => {
            let test = name.ends_with("_test.go");
            arguments.insert("mode".into(), json!(if test { "test" } else { "debug" }));
            arguments.insert("program".into(), json!(dir));
            arguments.insert("cwd".into(), json!(dir));
        }
        (AdapterKind::JsDebug, _) => {
            arguments.insert("program".into(), json!(file));
            arguments.insert("cwd".into(), json!(root));
        }
        (AdapterKind::Python, _) => {
            arguments.insert("program".into(), json!(file));
            arguments.insert("cwd".into(), json!(root));
            arguments.insert("console".into(), json!("internalConsole"));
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

/// The Cargo profile debug builds use: the dev profile with full debug information, which a Cargo configuration may
/// lower to line tables and so leave the debugger without variables. It is defined through the environment, so the
/// project's own files stay untouched, and builds into a folder of its own, so the dev build is not invalidated.
const PROFILE: &str = "ide-debug";

/// The login shell's environment with `PROFILE` defined.
fn build_env(adapters: &Adapters) -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = adapters
        .env()
        .iter()
        .filter(|(key, _)| !key.starts_with("CARGO_PROFILE_IDE_DEBUG_"))
        .cloned()
        .collect();
    env.push(("CARGO_PROFILE_IDE_DEBUG_INHERITS".into(), "dev".into()));
    env.push(("CARGO_PROFILE_IDE_DEBUG_DEBUG".into(), "true".into()));
    env
}

/// A target of a Cargo package, as `cargo metadata` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Target {
    name: String,
    kinds: Vec<String>,
    src_path: PathBuf,
}

/// What to build so the file can be debugged.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Plan {
    package: String,
    /// `build` or `test`.
    command: &'static str,
    /// Such as `--bin`, `--test`, `--example` or `--lib`.
    selector: &'static str,
    /// The target's name; empty for `--lib`.
    target: String,
    /// The target kind the artifact carries, such as `bin` or `lib`.
    kind: &'static str,
}

fn rust(
    adapters: &Adapters,
    file: &Path,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<LaunchConfig, CurrentError> {
    let program = tool::which("cargo", adapters.path()).ok_or(CurrentError::Missing("cargo"))?;
    // Cargo names folders without symbolic links, such as /private/var for /var.
    let file = &std::fs::canonicalize(file).unwrap_or_else(|_| file.to_path_buf());
    let env = build_env(adapters);
    let helper = Helper {
        supervisor: adapters.supervisor(),
        env: &env,
        timeout: BUILD_TIMEOUT,
        cancel: Some(cancel),
    };
    let source = source_of(file)?;
    let cargo = Cargo::Here {
        program: &program,
        helper: &helper,
    };
    let (mut config, manifest_dir) = rust_with(&cargo, file, &source, line)?;
    if let Some(commands) = rust_formatters(&helper, &manifest_dir) {
        config.arguments.insert("initCommands".into(), json!(commands));
    }
    Ok(config)
}

/// The text of `file`, which tells whether it has a `main` or tests.
pub(crate) fn source_of(file: &Path) -> Result<String, CurrentError> {
    std::fs::read_to_string(file).map_err(|error| CurrentError::Unread(file.to_path_buf(), error.explain()))
}

/// Where Cargo runs: on this Mac, or on the server of a remote workspace, where every path is one there.
pub(crate) enum Cargo<'a> {
    /// `program` of the login shell's PATH, run by `helper`.
    Here { program: &'a Path, helper: &'a Helper<'a> },
    /// `cargo` of the `PATH` there.
    There {
        adapters: &'a Adapters,
        there: &'a dyn crate::There,
        cancel: &'a Cancel,
    },
}

impl Cargo<'_> {
    /// Runs Cargo with `args` in `dir`, in the profile `PROFILE` defined through the environment.
    pub(crate) fn run(&self, args: &[&str], dir: &Path, line: &mut dyn FnMut(&str)) -> Result<tool::Output, RunError> {
        match self {
            Cargo::Here { program, helper } => helper.run(program, args, dir, line),
            Cargo::There {
                adapters,
                there,
                cancel,
            } => {
                let env = [
                    ("CARGO_PROFILE_IDE_DEBUG_INHERITS", "dev"),
                    ("CARGO_PROFILE_IDE_DEBUG_DEBUG", "true"),
                ];
                let dir = dir.to_string_lossy();
                let script = crate::there::scripts::command(there.tools().as_deref(), &dir, "cargo", args, &env);
                crate::there::run(
                    adapters.supervisor(),
                    adapters.env(),
                    *there,
                    &script,
                    BUILD_TIMEOUT,
                    Some(cancel),
                    line,
                )
            }
        }
    }
}

/// Builds the program `file` belongs to with `cargo`, `file` as Cargo names it and `source` its text, and returns
/// its configuration and the package's folder.
pub(crate) fn rust_with(
    cargo: &Cargo<'_>,
    file: &Path,
    source: &str,
    line: &mut dyn FnMut(&str),
) -> Result<(LaunchConfig, PathBuf), CurrentError> {
    let dir = file.parent().ok_or(CurrentError::NoPackage)?;
    let metadata = cargo
        .run(&["metadata", "--no-deps", "--format-version", "1"], dir, &mut |_| {})
        .map_err(stopped)?;
    if !metadata.succeeded() {
        if metadata.ending == ide_process::Ending::Code(127) {
            return Err(CurrentError::Missing("cargo"));
        }
        return Err(CurrentError::Build(metadata.stderr));
    }
    let metadata: Value = serde_json::from_str(&metadata.stdout).map_err(|e| CurrentError::Build(e.to_string()))?;
    let (package, manifest_dir, targets) = package_of(&metadata, file).ok_or(CurrentError::NoPackage)?;
    let plan = plan(&package, &targets, file, source)?;
    let mut args = vec![plan.command];
    if plan.command == "test" {
        args.push("--no-run");
    }
    args.extend([
        "--profile",
        PROFILE,
        "--message-format=json",
        "--package",
        &plan.package,
        plan.selector,
    ]);
    if !plan.target.is_empty() {
        args.push(&plan.target);
    }
    let output = cargo.run(&args, &manifest_dir, line).map_err(stopped)?;
    if !output.succeeded() {
        return Err(CurrentError::Build(build_errors(output)));
    }
    let program = executable(&output.stdout, &plan).ok_or(CurrentError::NoProgram)?;
    let mut arguments = Map::new();
    arguments.insert("program".into(), json!(program));
    arguments.insert("cwd".into(), json!(manifest_dir));
    arguments.insert("args".into(), json!([]));
    let name = if plan.target.is_empty() {
        format!("{} (tests)", plan.package)
    } else {
        plan.target.clone()
    };
    let config = LaunchConfig {
        name,
        kind: AdapterKind::Lldb,
        request: Request::Launch,
        arguments,
        process_pick: false,
    };
    Ok((config, manifest_dir))
}

/// The package whose folder holds `file`, the innermost if they nest: its name, folder and targets.
fn package_of(metadata: &Value, file: &Path) -> Option<(String, PathBuf, Vec<Target>)> {
    metadata
        .get("packages")?
        .as_array()?
        .iter()
        .filter_map(|package| {
            let manifest = PathBuf::from(package.get("manifest_path")?.as_str()?);
            let dir = manifest.parent()?.to_path_buf();
            file.starts_with(&dir).then_some((package, dir))
        })
        .max_by_key(|(_, dir)| dir.components().count())
        .map(|(package, dir)| {
            let targets = package
                .get("targets")
                .and_then(Value::as_array)
                .map(|list| list.iter().filter_map(target).collect())
                .unwrap_or_default();
            let name = package
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            (name, dir, targets)
        })
}

fn target(value: &Value) -> Option<Target> {
    Some(Target {
        name: value.get("name")?.as_str()?.to_string(),
        kinds: value
            .get("kind")?
            .as_array()?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect(),
        src_path: PathBuf::from(value.get("src_path")?.as_str()?),
    })
}

/// What to build for `file`: its own target if it is a target's root, the unit tests if it is a library's file with
/// tests, otherwise the package's binary; a library's file without tests has nothing to run. A binary's root runs the
/// binary even with tests in it, which are debugged one at a time instead.
fn plan(package: &str, targets: &[Target], file: &Path, source: &str) -> Result<Plan, CurrentError> {
    let make = |command, selector, target: &str, kind| Plan {
        package: package.to_string(),
        command,
        selector,
        target: target.to_string(),
        kind,
    };
    let has = |t: &Target, kind: &str| t.kinds.iter().any(|k| k == kind);
    if let Some(own) = targets.iter().find(|t| t.src_path == file) {
        if has(own, "bin") {
            return Ok(make("build", "--bin", &own.name, "bin"));
        }
        if has(own, "test") {
            return Ok(make("test", "--test", &own.name, "test"));
        }
        if has(own, "example") {
            return Ok(make("build", "--example", &own.name, "example"));
        }
    }
    let lib = targets
        .iter()
        .any(|t| has(t, "lib") || has(t, "rlib") || has(t, "proc-macro"));
    if source.contains("#[test]") && lib {
        return Ok(make("test", "--lib", "", "lib"));
    }
    let bins: Vec<&Target> = targets.iter().filter(|t| has(t, "bin")).collect();
    match bins.as_slice() {
        [only] => Ok(make("build", "--bin", &only.name, "bin")),
        [] if lib => Err(CurrentError::LibraryOnly(package.to_string())),
        [] => Err(CurrentError::NoProgram),
        many => match many.iter().find(|t| t.name == package) {
            Some(main) => Ok(make("build", "--bin", &main.name, "bin")),
            None => Err(CurrentError::WhichBinary(many.iter().map(|t| t.name.clone()).collect())),
        },
    }
}

/// The program the build made for `plan`, from cargo's JSON messages.
fn executable(stdout: &str, plan: &Plan) -> Option<PathBuf> {
    messages(stdout)
        .rev()
        .filter(|m| m.get("reason").and_then(Value::as_str) == Some("compiler-artifact"))
        .filter(|m| {
            let target = &m["target"];
            let kinds = target["kind"].as_array().map(Vec::as_slice).unwrap_or_default();
            let kind_matches = kinds.iter().any(|k| k.as_str() == Some(plan.kind))
                || (plan.kind == "lib" && kinds.iter().any(|k| matches!(k.as_str(), Some("rlib" | "proc-macro"))));
            let name_matches = plan.target.is_empty() || target["name"].as_str() == Some(plan.target.as_str());
            kind_matches && name_matches
        })
        .filter_map(|m| m.get("executable").and_then(Value::as_str).map(PathBuf::from))
        .next()
}

/// Cargo's JSON messages in `stdout`, where build scripts and procedural macros may write lines of their own.
fn messages(stdout: &str) -> impl DoubleEndedIterator<Item = Value> {
    stdout
        .lines()
        .filter(|line| line.starts_with('{'))
        .filter_map(|line| match serde_json::from_str(line) {
            Ok(message) => Some(message),
            Err(error) => {
                report("reading a message of Cargo's build", error);
                None
            }
        })
}

/// Why a build failed: the errors as rustc wrote them, or what Cargo wrote when no compiler said anything.
fn build_errors(output: tool::Output) -> String {
    let errors: String = messages(&output.stdout)
        .filter(|m| m.get("reason").and_then(Value::as_str) == Some("compiler-message"))
        .filter(|m| m["message"]["level"].as_str() == Some("error"))
        .filter_map(|m| m["message"]["rendered"].as_str().map(str::to_string))
        .collect();
    if errors.is_empty() { output.stderr } else { errors }
}

/// The error of a build step that did not end on its own: stopped by the user or at its time limit, or not started.
pub(crate) fn stopped(error: RunError) -> CurrentError {
    match error {
        RunError::Cancelled | RunError::Timeout => CurrentError::Cancelled,
        RunError::Start(error) => CurrentError::Build(error.to_string()),
    }
}

/// What is reported when the toolchain of a Rust program could not be asked for them.
pub(crate) const FORMATTERS: &str = "asking rustc for its LLDB formatters";

/// The commands that load the toolchain's LLDB formatters for Rust's types, as `rust-lldb` does. Newer toolchains
/// register them when `lldb_lookup.py` is imported and no longer ship the `lldb_commands` file older ones needed.
fn rust_formatters(helper: &Helper<'_>, dir: &Path) -> Option<Vec<String>> {
    let rustc = tool::which("rustc", tool::var(helper.env, "PATH"))?;
    let output = helper
        .run(&rustc, &["--print", "sysroot"], dir, &mut |_| {})
        .inspect_err(|error| report(FORMATTERS, error))
        .ok()?;
    let etc = Path::new(output.stdout.trim()).join("lib/rustlib/etc");
    let lookup = etc.join("lldb_lookup.py");
    if !lookup.is_file() {
        return None;
    }
    let mut commands = vec![format!("command script import \"{}\"", lookup.display())];
    let registration = etc.join("lldb_commands");
    if registration.is_file() {
        commands.push(format!("command source -s 0 \"{}\"", registration.display()));
    }
    Some(commands)
}

/// Fills in `program` of a configuration that asks Cargo to build it, as other editors' Rust configurations do:
/// `"cargo": {"args": ["build", "--bin=x"], "filter": {"name": "x", "kind": "bin"}}`.
pub(crate) fn resolve_cargo(
    adapters: &Adapters,
    root: &Path,
    arguments: &mut Map<String, Value>,
    cancel: &Cancel,
    line: &mut dyn FnMut(&str),
) -> Result<(), CurrentError> {
    if !arguments.contains_key("cargo") {
        return Ok(());
    }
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
    resolve_cargo_with(&cargo, root, arguments, line)
}

/// `resolve_cargo` with `cargo` where it runs, in `root` as Cargo names it.
pub(crate) fn resolve_cargo_with(
    cargo: &Cargo<'_>,
    root: &Path,
    arguments: &mut Map<String, Value>,
    line: &mut dyn FnMut(&str),
) -> Result<(), CurrentError> {
    let Some(cargo_config) = arguments.remove("cargo") else {
        return Ok(());
    };
    let mut args: Vec<String> = cargo_config
        .get("args")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_else(|| vec!["build".to_string()]);
    if args.first().is_some_and(|a| a == "test") && !args.iter().any(|a| a == "--no-run") {
        args.insert(1, "--no-run".into());
    }
    if !args.iter().any(|a| a == "--release" || a.starts_with("--profile")) {
        args.extend(["--profile".to_string(), PROFILE.to_string()]);
    }
    args.push("--message-format=json".into());
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let output = cargo.run(&refs, root, line).map_err(stopped)?;
    if !output.succeeded() {
        if output.ending == ide_process::Ending::Code(127) {
            return Err(CurrentError::Missing("cargo"));
        }
        return Err(CurrentError::Build(build_errors(output)));
    }
    let filter = cargo_config.get("filter");
    let wanted_name = filter.and_then(|f| f.get("name")).and_then(Value::as_str);
    let wanted_kind = filter.and_then(|f| f.get("kind")).and_then(Value::as_str);
    let programs: Vec<PathBuf> = messages(&output.stdout)
        .filter(|m| m.get("reason").and_then(Value::as_str) == Some("compiler-artifact"))
        .filter(|m| wanted_name.is_none_or(|n| m["target"]["name"].as_str() == Some(n)))
        .filter(|m| {
            wanted_kind.is_none_or(|k| {
                m["target"]["kind"]
                    .as_array()
                    .is_some_and(|kinds| kinds.iter().any(|x| x.as_str() == Some(k)))
            })
        })
        .filter_map(|m| m.get("executable").and_then(Value::as_str).map(PathBuf::from))
        .collect();
    match programs.as_slice() {
        [one] => {
            arguments.insert("program".into(), json!(one));
            Ok(())
        }
        [] => Err(CurrentError::NoProgram),
        many => Err(CurrentError::WhichBinary(
            many.iter().map(|p| p.display().to_string()).collect(),
        )),
    }
}

#[cfg(test)]
#[path = "current_tests.rs"]
mod cargo_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn targets() -> Vec<Target> {
        let target = |name: &str, kind: &str, path: &str| Target {
            name: name.into(),
            kinds: vec![kind.into()],
            src_path: PathBuf::from(path),
        };
        vec![
            target("app", "lib", "/p/src/lib.rs"),
            target("app", "bin", "/p/src/main.rs"),
            target("tool", "bin", "/p/src/bin/tool.rs"),
            target("api", "test", "/p/tests/api.rs"),
            target("demo", "example", "/p/examples/demo.rs"),
        ]
    }

    fn planned(file: &str, source: &str) -> Result<(String, &'static str, &'static str), CurrentError> {
        plan("app", &targets(), Path::new(file), source).map(|p| (p.target, p.command, p.selector))
    }

    #[test]
    fn the_file_decides_between_a_binary_its_tests_and_the_packages_binary() {
        assert_eq!(
            planned("/p/src/bin/tool.rs", "fn main() {}"),
            Ok(("tool".into(), "build", "--bin"))
        );
        assert_eq!(
            planned("/p/tests/api.rs", "#[test] fn t() {}"),
            Ok(("api".into(), "test", "--test"))
        );
        assert_eq!(
            planned("/p/examples/demo.rs", ""),
            Ok(("demo".into(), "build", "--example"))
        );
        assert_eq!(
            planned("/p/src/parse.rs", "#[test]\nfn t() {}"),
            Ok((String::new(), "test", "--lib"))
        );
        assert_eq!(
            planned("/p/src/parse.rs", "pub fn f() {}"),
            Ok(("app".into(), "build", "--bin"))
        );
        assert_eq!(
            planned(
                "/p/src/main.rs",
                "fn main() {}\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn t() {}\n}"
            ),
            Ok(("app".into(), "build", "--bin")),
            "a binary's root with tests still runs the binary"
        );
    }

    #[test]
    fn several_binaries_without_the_packages_own_need_a_configuration() {
        let only_bins: Vec<Target> = targets().into_iter().filter(|t| t.name == "tool").collect();
        let mut two = only_bins.clone();
        two.push(Target {
            name: "other".into(),
            ..only_bins[0].clone()
        });
        let result = plan("app", &two, Path::new("/p/src/util.rs"), "");
        assert_eq!(
            result,
            Err(CurrentError::WhichBinary(vec!["tool".into(), "other".into()]))
        );
    }

    #[test]
    fn a_library_file_without_tests_has_no_program_and_one_with_tests_runs_them() {
        let lib: Vec<Target> = targets().into_iter().filter(|t| t.kinds == ["lib"]).collect();
        let file = Path::new("/p/src/capabilities.rs");
        assert_eq!(
            plan("app", &lib, file, "use std::fmt;\npub struct Caps {}\n"),
            Err(CurrentError::LibraryOnly("app".into()))
        );
        let tests = plan("app", &lib, file, "#[test]\nfn t() {}").map(|p| (p.command, p.selector));
        assert_eq!(tests, Ok(("test", "--lib")));
    }

    #[test]
    fn the_program_is_read_from_cargos_messages() {
        let stdout = r#"{"reason":"compiler-artifact","target":{"name":"app","kind":["lib"]},"executable":null}
{"reason":"compiler-artifact","target":{"name":"app","kind":["lib"]},"profile":{"test":true},"executable":"/p/target/debug/deps/app-1f"}
{"reason":"compiler-artifact","target":{"name":"tool","kind":["bin"]},"executable":"/p/target/debug/tool"}
{"reason":"build-finished","success":true}"#;
        let lib = Plan {
            package: "app".into(),
            command: "test",
            selector: "--lib",
            target: String::new(),
            kind: "lib",
        };
        assert_eq!(
            executable(stdout, &lib),
            Some(PathBuf::from("/p/target/debug/deps/app-1f"))
        );
        let tool = Plan {
            target: "tool".into(),
            kind: "bin",
            ..lib
        };
        assert_eq!(executable(stdout, &tool), Some(PathBuf::from("/p/target/debug/tool")));
        let output = tool::Output {
            ending: ide_process::Ending::Code(101),
            stdout: r#"{"reason":"compiler-message","message":{"level":"error","rendered":"error[E0425]: x\n"}}"#
                .into(),
            stderr: "Compiling".into(),
        };
        assert_eq!(build_errors(output), "error[E0425]: x\n");
    }

    #[test]
    fn go_node_and_python_files_need_no_build_and_untrusted_folders_nothing() {
        let adapters = Adapters::with_tools(&ide_process::Supervisor::new(), Vec::new(), PathBuf::from("/none"));
        let go = current_program(
            &adapters,
            Path::new("/p"),
            true,
            Path::new("/p/cmd/x_test.go"),
            "go",
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(
            (go.arguments["mode"].as_str(), go.arguments["program"].as_str()),
            (Some("test"), Some("/p/cmd"))
        );
        let py = current_program(
            &adapters,
            Path::new("/p"),
            true,
            Path::new("/p/a.py"),
            "python",
            &Cancel::new(),
            &mut |_| {},
        )
        .unwrap();
        assert_eq!(py.kind, AdapterKind::Python);
        let untrusted = current_program(
            &adapters,
            Path::new("/p"),
            false,
            Path::new("/p/a.py"),
            "python",
            &Cancel::new(),
            &mut |_| {},
        );
        assert_eq!(untrusted, Err(CurrentError::Untrusted));
        let cpp = current_program(
            &adapters,
            Path::new("/p"),
            true,
            Path::new("/p/a.cpp"),
            "cpp",
            &Cancel::new(),
            &mut |_| {},
        );
        assert!(matches!(cpp, Err(CurrentError::Unsupported(_))));
    }

    #[test]
    fn a_file_in_a_language_without_a_debugger_is_refused_by_that_language() {
        let adapters = Adapters::with_tools(&ide_process::Supervisor::new(), Vec::new(), PathBuf::from("/none"));
        for language in ["markdown", "json", ""] {
            let refused = current_program(
                &adapters,
                Path::new("/p"),
                true,
                Path::new("/p/notes"),
                language,
                &Cancel::new(),
                &mut |_| {},
            );
            assert_eq!(refused, Err(CurrentError::Unsupported(language.into())));
        }
    }
}
