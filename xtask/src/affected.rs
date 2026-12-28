//! `cargo xtask test-affected`, the tests of `make check`: those of the workspace crates a change touches and of every
//! crate that depends on them, with the change counted from the upstream branch, so commits not yet pushed count too.
//! The build and the run each have the time limit of `crate::time_limit` (E353).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::time_limit::{self, Stop};
use crate::{EXTENSION_SERVICE, flags, root, stdout};

/// Files at the top of the workspace whose change can alter the build or the result of any crate.
const EVERYTHING: &[&str] = &[
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".clippy.toml",
    ".cargo/",
    ".config/",
];

#[derive(Debug, Clone)]
pub(crate) struct Package {
    pub(crate) name: String,
    pub(crate) dir: PathBuf,
    pub(crate) member: bool,
    pub(crate) deps: Vec<String>,
}

/// What `cargo test` runs.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Plan {
    Workspace,
    Packages(Vec<String>),
}

pub(crate) fn test_affected(args: &[String]) -> Result<(), String> {
    let [all] = flags(args, ["--all"])?;
    let root = root();
    let packages = packages(&root)?;
    let plan = if all {
        Plan::Workspace
    } else {
        let mut changed = changed_files(&root)?;
        changed.extend(changed_outside(&root, &packages)?);
        plan(&root, &packages, &changed)
    };
    match &plan {
        Plan::Workspace => println!("test-affected: every crate of the workspace"),
        Plan::Packages(names) if names.is_empty() => {
            println!("test-affected: no crate changed since the upstream branch, no tests to run");
        }
        Plan::Packages(names) => println!("test-affected: {}", names.join(", ")),
    }
    let mut failed = Vec::new();
    for selection in runs(&plan) {
        match run_tests(&root, &selection) {
            Err(why) if why == Stop::Interrupted.to_string() => return Err(why),
            result => failed.extend(result.err()),
        }
    }
    if failed.is_empty() {
        Ok(())
    } else {
        Err(failed.join("\n"))
    }
}

/// What each `cargo test` of `plan` selects. The service for extensions gets a run of its own, since cargo builds
/// Tree-sitter with Wasmtime for every crate of a run that has it in.
fn runs(plan: &Plan) -> Vec<Vec<&str>> {
    let service = vec!["--package", EXTENSION_SERVICE];
    match plan {
        Plan::Workspace => vec![vec!["--workspace", "--exclude", EXTENSION_SERVICE], service],
        Plan::Packages(names) => {
            let others: Vec<&str> = names
                .iter()
                .filter(|name| *name != EXTENSION_SERVICE)
                .flat_map(|name| ["--package", name])
                .collect();
            let alone = names.iter().any(|name| name == EXTENSION_SERVICE).then_some(service);
            (!others.is_empty())
                .then_some(others)
                .into_iter()
                .chain(alone)
                .collect()
        }
    }
}

fn run_tests(root: &Path, selection: &[&str]) -> Result<(), String> {
    let mut build = Command::new("cargo");
    build.args(["test", "--locked", "--no-run"]).args(selection);
    time_limit::run(build.current_dir(root), time_limit::LIMIT).map_err(|stop| stop.to_string())?;
    let mut cargo = Command::new("cargo");
    cargo.args(["test", "--locked", "--no-fail-fast"]).args(selection);
    match time_limit::run_naming(cargo.current_dir(root), time_limit::LIMIT) {
        Ok(()) => Ok(()),
        Err((Stop::Failed(_), failed)) if !failed.is_empty() => again(&failed, |binary| {
            let mut cargo = Command::new("cargo");
            cargo.args(["test", "--locked"]).args(binary.split_whitespace());
            time_limit::run(cargo.current_dir(root), time_limit::LIMIT)
        }),
        Err((stop, _)) => Err(stop.to_string()),
    }
}

/// Runs each of the test binaries `failed` once more on its own, as a test that failed only under the load of the others
/// passes then; the error names those that failed again.
fn again(failed: &[String], mut run: impl FnMut(&str) -> Result<(), Stop>) -> Result<(), String> {
    let mut still = Vec::new();
    for binary in failed {
        println!("test-affected: {binary} failed beside the others, running it again alone");
        match run(binary) {
            Ok(()) => println!("warning: {binary} passed alone, so one of its tests is flaky"),
            Err(Stop::Interrupted) => return Err(Stop::Interrupted.to_string()),
            Err(_) => still.push(binary.as_str()),
        }
    }
    if still.is_empty() {
        Ok(())
    } else {
        Err(format!("tests failed twice: {}", still.join(", ")))
    }
}

/// The folders in `root`, from there, of the crates `names` and of every crate they depend on.
pub(crate) fn folders(root: &Path, names: &[&str]) -> Result<Vec<String>, String> {
    below(root, &packages(root)?, names)
}

fn below(root: &Path, packages: &[Package], names: &[&str]) -> Result<Vec<String>, String> {
    let mut todo: Vec<&str> = names.to_vec();
    let mut reached: BTreeSet<&str> = BTreeSet::new();
    let mut folders = BTreeSet::new();
    while let Some(name) = todo.pop() {
        if !reached.insert(name) {
            continue;
        }
        match packages.iter().find(|package| package.name == name) {
            Some(package) => {
                todo.extend(package.deps.iter().map(String::as_str));
                if let Ok(folder) = package.dir.strip_prefix(root) {
                    folders.insert(folder.to_string_lossy().into_owned());
                }
            }
            None if names.contains(&name) => return Err(format!("the workspace has no crate {name}")),
            None => {}
        }
    }
    Ok(folders.into_iter().collect())
}

/// The workspace crates to test after `changed`, absolute paths of changed files.
pub(crate) fn plan(root: &Path, packages: &[Package], changed: &[PathBuf]) -> Plan {
    let everything = changed.iter().any(|file| {
        file.strip_prefix(root).is_ok_and(|relative| {
            let relative = relative.to_string_lossy();
            EVERYTHING
                .iter()
                .any(|top| relative == top.trim_end_matches('/') || (top.ends_with('/') && relative.starts_with(top)))
        })
    });
    if everything {
        return Plan::Workspace;
    }
    let mut dependents: HashMap<&str, Vec<&str>> = HashMap::new();
    for package in packages {
        for dep in &package.deps {
            dependents.entry(dep.as_str()).or_default().push(&package.name);
        }
    }
    let mut todo: Vec<&str> = changed.iter().filter_map(|file| owner(packages, file)).collect();
    let mut reached: HashSet<&str> = HashSet::new();
    while let Some(name) = todo.pop() {
        if reached.insert(name) {
            todo.extend(dependents.get(name).into_iter().flatten().copied());
        }
    }
    let members: BTreeSet<&str> = packages.iter().filter(|p| p.member).map(|p| p.name.as_str()).collect();
    let chosen: Vec<String> = members
        .iter()
        .filter(|name| reached.contains(*name))
        .map(|name| (*name).to_string())
        .collect();
    if !chosen.is_empty() && chosen.len() == members.len() {
        Plan::Workspace
    } else {
        Plan::Packages(chosen)
    }
}

/// The crate whose folder holds `file` most closely.
fn owner<'a>(packages: &'a [Package], file: &Path) -> Option<&'a str> {
    packages
        .iter()
        .filter(|package| file.starts_with(&package.dir))
        .max_by_key(|package| package.dir.components().count())
        .map(|package| package.name.as_str())
}

/// The crates built from folders, the workspace's and the path dependencies, from `cargo metadata`.
fn packages(root: &Path) -> Result<Vec<Package>, String> {
    let text = stdout(
        Command::new("cargo")
            .args(["metadata", "--format-version", "1", "--locked"])
            .current_dir(root),
    )?;
    let metadata: Value = serde_json::from_str(&text).map_err(|e| format!("cargo metadata: {e}"))?;
    parse_metadata(&metadata).ok_or_else(|| "cargo metadata: unexpected shape".into())
}

pub(crate) fn parse_metadata(metadata: &Value) -> Option<Vec<Package>> {
    let members: HashSet<&str> = metadata["workspace_members"]
        .as_array()?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let mut names: HashMap<&str, &str> = HashMap::new();
    let mut found = Vec::new();
    for package in metadata["packages"].as_array()? {
        let id = package["id"].as_str()?;
        let name = package["name"].as_str()?;
        names.insert(id, name);
        if package["source"].is_null() {
            let dir = Path::new(package["manifest_path"].as_str()?).parent()?.to_path_buf();
            found.push((id, name, dir));
        }
    }
    let mut deps: HashMap<&str, Vec<String>> = HashMap::new();
    for node in metadata["resolve"]["nodes"].as_array()? {
        let id = node["id"].as_str()?;
        let of: Vec<String> = node["deps"]
            .as_array()?
            .iter()
            .filter_map(|dep| names.get(dep["pkg"].as_str()?).map(|name| (*name).to_string()))
            .collect();
        deps.insert(id, of);
    }
    Some(
        found
            .into_iter()
            .map(|(id, name, dir)| Package {
                name: name.to_string(),
                dir,
                member: members.contains(id),
                deps: deps.remove(id).unwrap_or_default(),
            })
            .collect(),
    )
}

/// The files of this repository that differ from the upstream branch, or from HEAD without one, untracked included.
fn changed_files(root: &Path) -> Result<Vec<PathBuf>, String> {
    let git = |args: &[&str]| stdout(Command::new("git").arg("-C").arg(root).args(args));
    let base = git(&["merge-base", "HEAD", "@{upstream}"]).unwrap_or_else(|_| "HEAD".into());
    let tracked = git(&["diff", "--name-only", "--no-renames", "-z", base.trim()])?;
    let untracked = git(&["ls-files", "--others", "--exclude-standard", "-z"])?;
    Ok(tracked
        .split('\0')
        .chain(untracked.split('\0'))
        .filter(|path| !path.is_empty())
        .map(|path| root.join(path))
        .collect())
}

/// The folders of path dependencies outside this repository, such as the sibling repositories, with changes not yet
/// committed there.
fn changed_outside(root: &Path, packages: &[Package]) -> Result<Vec<PathBuf>, String> {
    let mut changed = Vec::new();
    for package in packages.iter().filter(|p| !p.dir.starts_with(root)) {
        let status =
            stdout(
                Command::new("git")
                    .arg("-C")
                    .arg(&package.dir)
                    .args(["status", "--porcelain", "-z", "--", "."]),
            )?;
        if !status.is_empty() {
            changed.push(package.dir.clone());
        }
    }
    Ok(changed)
}

#[cfg(test)]
#[path = "affected_tests.rs"]
mod tests;
