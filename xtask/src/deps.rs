//! Dependencies no code uses, taken over from Tapa's xtask (F19 in docs/phase-15.md): cargo's own lint cannot leave
//! out the workspace-hack, which no code uses by design (E194), so this check reads each member's sources for the
//! name of each of its dependencies instead. Those unused when the check came over are a ratchet in `KNOWN`.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

use crate::root;

/// The dependency every member has and no code uses (E194).
pub(crate) const HACK: &str = "ide-workspace-hack";

/// The dependencies no code used when the check came over, as package, name in code and kind; an allow-list that may
/// only shrink: an entry whose dependency is used or gone must leave it.
const KNOWN: &[(&str, &str, &str)] = &[
    ("ide-app", "objc2_core_image", "normal"),
    ("ide-app", "objc2_user_notifications", "normal"),
    ("ide-opencode", "serde", "normal"),
    ("ide-ui-agent", "objc2_user_notifications", "normal"),
    ("ide-ui-debug", "block2", "normal"),
    ("ide-ui-lsp", "objc2_quartz_core", "normal"),
];

/// A member's dependency as cargo names it in code.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Dependency {
    package: String,
    name: String,
    kind: &'static str,
}

/// The output of `cargo metadata --no-deps` for the workspace.
pub(crate) fn metadata() -> Result<Value, String> {
    let output = Command::new(env!("CARGO"))
        .current_dir(root())
        .args([
            "metadata",
            "--no-deps",
            "--format-version",
            "1",
            "--offline",
            "--locked",
        ])
        .output()
        .map_err(|e| format!("cargo metadata: {e}"))?;
    if !output.status.success() {
        return Err(format!("cargo metadata: {}", String::from_utf8_lossy(&output.stderr)));
    }
    serde_json::from_slice(&output.stdout).map_err(|e| format!("cargo metadata: {e}"))
}

/// What is wrong with the dependencies of the members in `metadata` against `KNOWN`, and how many are unused.
pub(crate) fn check(metadata: &Value) -> Result<(usize, Vec<String>), String> {
    let mut unused = Vec::new();
    for (dir, dependencies) in members(metadata)? {
        let mut sources = String::new();
        for file in rust_files(&dir) {
            sources.push_str(&std::fs::read_to_string(&file).map_err(|e| format!("{}: {e}", file.display()))?);
            sources.push('\n');
        }
        unused.extend(dependencies.into_iter().filter(|d| !mentions(&sources, &d.name)));
    }
    Ok((unused.len(), review(&unused, KNOWN)))
}

/// What is wrong between the `unused` dependencies and the `known` ones.
fn review(unused: &[Dependency], known: &[(&str, &str, &str)]) -> Vec<String> {
    let is_known = |d: &Dependency| known.contains(&(d.package.as_str(), d.name.as_str(), d.kind));
    let new = unused.iter().filter(|d| !is_known(d)).map(|d| {
        format!(
            "{}: the {} dependency {} is used nowhere; remove it from its Cargo.toml",
            d.package, d.kind, d.name
        )
    });
    let gone = known
        .iter()
        .filter(|(package, name, kind)| {
            !unused
                .iter()
                .any(|d| d.package == *package && d.name == *name && d.kind == *kind)
        })
        .map(|(package, name, kind)| {
            format!(
                "{package}: the {kind} dependency {name} is used or gone: remove it from KNOWN in xtask/src/deps.rs"
            )
        });
    new.chain(gone).collect()
}

/// Each member's folder with its dependencies but the workspace-hack, by the name code uses for them.
fn members(metadata: &Value) -> Result<Vec<(PathBuf, Vec<Dependency>)>, String> {
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata lists no packages")?;
    let mut members = Vec::new();
    for package in packages {
        let name = package["name"].as_str().unwrap_or_default();
        if name == HACK {
            continue;
        }
        let manifest = PathBuf::from(package["manifest_path"].as_str().unwrap_or_default());
        let dir = manifest.parent().map(Path::to_path_buf).unwrap_or_default();
        let dependencies = package["dependencies"]
            .as_array()
            .map(|all| {
                all.iter()
                    .filter(|dependency| dependency["name"].as_str() != Some(HACK))
                    .map(|dependency| Dependency {
                        package: name.to_string(),
                        name: dependency["rename"]
                            .as_str()
                            .or_else(|| dependency["name"].as_str())
                            .unwrap_or_default()
                            .replace('-', "_"),
                        kind: match dependency["kind"].as_str() {
                            Some("dev") => "dev",
                            Some("build") => "build",
                            _ => "normal",
                        },
                    })
                    .collect()
            })
            .unwrap_or_default();
        members.push((dir, dependencies));
    }
    Ok(members)
}

/// The Rust files of the member in `dir`, its nested members aside.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name();
            let skipped = name == "target" || name.to_string_lossy().starts_with('.');
            if path.is_dir() && !skipped && (folder == dir || !path.join("Cargo.toml").is_file()) {
                if folder == dir && matches!(name.to_str(), Some("crates" | "xtask" | "vendor" | "fuzz")) {
                    continue;
                }
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files
}

/// Whether `sources` name `name` as a whole word.
fn mentions(sources: &str, name: &str) -> bool {
    sources.match_indices(name).any(|(at, _)| {
        let before = sources[..at].chars().next_back();
        let after = sources[at + name.len()..].chars().next();
        let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        !word(before) && !word(after)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_counts_only_as_a_whole_word() {
        assert!(mentions("use serde_json::Value;", "serde_json"));
        assert!(mentions("x = libc::getpid();", "libc"));
        assert!(!mentions("use serde_json::Value;", "serde"));
        assert!(!mentions("my_libc_wrapper()", "libc"));
    }

    #[test]
    fn dependencies_are_named_as_code_names_them_and_the_hack_is_left_out() {
        let metadata = serde_json::json!({"packages": [
            {"name": "a", "manifest_path": "/r/crates/a/Cargo.toml", "dependencies": [
                {"name": "ide-core", "rename": null, "kind": null},
                {"name": "objc2", "rename": "objc", "kind": "dev"},
                {"name": "ide-workspace-hack", "rename": null, "kind": null}
            ]},
            {"name": "ide-workspace-hack", "manifest_path": "/r/crates/h/Cargo.toml", "dependencies": []}
        ]});
        let members = members(&metadata).unwrap();
        assert_eq!(members.len(), 1);
        assert_eq!(members[0].0, PathBuf::from("/r/crates/a"));
        let names: Vec<(&str, &str)> = members[0].1.iter().map(|d| (d.name.as_str(), d.kind)).collect();
        assert_eq!(names, [("ide_core", "normal"), ("objc", "dev")]);
    }

    #[test]
    fn the_known_unused_may_only_shrink() {
        let unused = |package: &str, name: &str| Dependency {
            package: package.into(),
            name: name.into(),
            kind: "normal",
        };
        let found = [unused("a", "libc")];
        assert!(review(&found, &[("a", "libc", "normal")]).is_empty());
        let new = review(&[unused("a", "libc"), unused("b", "regex")], &[("a", "libc", "normal")]);
        assert_eq!(
            new,
            ["b: the normal dependency regex is used nowhere; remove it from its Cargo.toml"]
        );
        let gone = review(&[], &[("a", "libc", "normal")]);
        assert!(
            gone[0].contains("remove it from KNOWN in xtask/src/deps.rs"),
            "{gone:?}"
        );
    }
}
