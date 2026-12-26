//! What the dynamic sources read from files (E16): git's refs and config, `package.json`, Makefiles, justfiles,
//! Cargo manifests and the SSH configuration. Nothing here runs a program.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use ide_core::atomic_write;
use ide_core::diag::{report, unless_missing};
use ide_core::small_file::{self, Links};
use ide_git_files::{self as git_files, config, unless_unread};

/// The most names a source gives.
pub(crate) const MOST: usize = 500;

/// The longest manifest, Makefile, justfile or ssh file read.
const MAX_FILE: u64 = 16 << 20;

/// What is reported when a source of suggestions cannot be read, which leaves them without its names.
const READING: &str = "reading names for the command line";

/// The text of a project's or the user's file, through a link as these often are; a pipe, a device or a file above
/// `MAX_FILE` gives none.
fn text(path: &Path) -> Option<String> {
    unless_missing(READING, path, small_file::read_to_string(path, MAX_FILE, Links::Follow))
}

/// The Cargo manifest at `path`; an empty one where it cannot be read.
fn manifest(path: &Path) -> toml::Table {
    let Some(text) = text(path) else {
        return toml::Table::new();
    };
    text.parse().unwrap_or_else(|error: toml::de::Error| {
        report(READING, format_args!("{}: {}", path.display(), error.message()));
        toml::Table::new()
    })
}

/// What is in `dir`; nothing where there is no such folder.
fn entries(dir: &Path) -> Vec<PathBuf> {
    unless_missing(READING, dir, atomic_write::entries(dir)).unwrap_or_default()
}

/// `name` in `folder` or the nearest folder above it.
pub(crate) fn upwards(folder: &Path, names: &[&str]) -> Option<PathBuf> {
    folder
        .ancestors()
        .flat_map(|dir| names.iter().map(move |name| dir.join(name)))
        .find(|path| path.exists())
}

/// The repository's shared git folder for `folder`: `.git`, a worktree's `commondir` followed.
fn git_dir(folder: &Path) -> Option<PathBuf> {
    let found = git_files::find(folder)
        .inspect_err(|error| report(READING, format_args!("{}: {error}", folder.display())))
        .ok()?;
    Some(found?.common)
}

/// Local branches, most lately changed first, then remote ones without a local namesake.
pub(crate) fn git_branches(folder: &Path) -> Vec<String> {
    let Some(dir) = git_dir(folder) else {
        return Vec::new();
    };
    let mut local: Vec<(SystemTime, String)> = Vec::new();
    refs_under(&dir.join("refs/heads"), "", &mut local);
    let mut remote: Vec<(SystemTime, String)> = Vec::new();
    refs_under(&dir.join("refs/remotes"), "", &mut remote);
    let packed = dir.join("packed-refs");
    if let Some(packed) = unless_unread(&packed, git_files::file(&packed)) {
        packed_branches(&packed, &mut local, &mut remote);
    }
    offered(local, remote)
}

/// The branches `packed` lists as `packed-refs` keeps them, the local ones into `local` and the remote-tracking ones
/// into `remote`.
pub(crate) fn packed_branches(
    packed: &str,
    local: &mut Vec<(SystemTime, String)>,
    remote: &mut Vec<(SystemTime, String)>,
) {
    for (_, name) in git_files::packed_refs(packed) {
        if let Some(branch) = name.strip_prefix("refs/heads/") {
            local.push((SystemTime::UNIX_EPOCH, branch.to_string()));
        } else if let Some(branch) = name.strip_prefix("refs/remotes/") {
            remote.push((SystemTime::UNIX_EPOCH, branch.to_string()));
        }
    }
}

/// The branches to offer of `local` and `remote` ones with the time each last changed: the local ones most lately
/// changed first, then the remote ones without a local namesake.
pub(crate) fn offered(mut local: Vec<(SystemTime, String)>, mut remote: Vec<(SystemTime, String)>) -> Vec<String> {
    local.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    remote.sort_by_key(|entry| std::cmp::Reverse(entry.0));
    let mut names: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
    for (_, name) in local {
        if names.len() == MOST {
            return names;
        }
        if seen.insert(name.clone()) {
            names.push(name);
        }
    }
    for (_, name) in remote {
        if names.len() == MOST {
            break;
        }
        let short = name.split_once('/').map_or(name.as_str(), |(_, rest)| rest);
        if short != "HEAD" && !seen.contains(short) && seen.insert(name.clone()) {
            names.push(name);
        }
    }
    names
}

fn refs_under(dir: &Path, prefix: &str, out: &mut Vec<(SystemTime, String)>) {
    for path in entries(dir) {
        let Some(name) = path.file_name() else { continue };
        let name = format!("{prefix}{}", name.to_string_lossy());
        let Some(meta) = unless_missing(READING, &path, path.symlink_metadata()) else {
            continue;
        };
        if meta.is_dir() {
            refs_under(&path, &format!("{name}/"), out);
        } else if out.len() < MOST * 4 {
            out.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name));
        }
    }
}

/// The remotes named in the repository's config.
pub(crate) fn git_remotes(folder: &Path) -> Vec<String> {
    let config = git_dir(folder).map(|dir| dir.join("config"));
    let Some(config) = config.and_then(|config| unless_unread(&config, git_files::file(&config))) else {
        return Vec::new();
    };
    remotes_in(&config)
}

/// The remotes a repository's `config` names, as git reads it; none when git would not read it.
pub(crate) fn remotes_in(text: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let read = config::each_entry(text.as_bytes(), |entry| {
        if entry.section == b"remote"
            && let Some(name) = entry.subsection.and_then(|name| String::from_utf8(name).ok())
            && !names.contains(&name)
            && names.len() < MOST
        {
            names.push(name);
        }
    });
    if read.is_err() {
        return Vec::new();
    }
    names
}

/// The scripts of the nearest `package.json`, each with its command as the description.
pub(crate) fn package_scripts(folder: &Path) -> Vec<(String, Option<String>)> {
    let Some(path) = upwards(folder, &["package.json"]) else {
        return Vec::new();
    };
    let Some(text) = text(&path) else {
        return Vec::new();
    };
    let json: serde_json::Value = match serde_json::from_str(&text) {
        Ok(json) => json,
        Err(error) => {
            report(READING, format_args!("{}: {error}", path.display()));
            return Vec::new();
        }
    };
    json.get("scripts")
        .and_then(serde_json::Value::as_object)
        .map(|scripts| {
            scripts
                .iter()
                .map(|(name, command)| (name.clone(), command.as_str().map(str::to_string)))
                .collect()
        })
        .unwrap_or_default()
}

/// The targets of the Makefile in `folder`, as `make` finds it.
pub(crate) fn make_targets(folder: &Path) -> Vec<String> {
    let Some(text) = ["GNUmakefile", "makefile", "Makefile"]
        .iter()
        .find_map(|name| text(&folder.join(name)))
    else {
        return Vec::new();
    };
    let mut targets = Vec::new();
    for line in text.lines() {
        if line.starts_with(['\t', ' ', '#', '.']) {
            continue;
        }
        let Some((head, rest)) = line.split_once(':') else {
            continue;
        };
        if rest.starts_with('=') || head.contains('=') || head.contains('$') || head.contains('%') {
            continue;
        }
        for target in head.split_whitespace() {
            if !targets.iter().any(|t| t == target) {
                targets.push(target.to_string());
            }
        }
    }
    targets.truncate(MOST);
    targets
}

/// The recipes of the nearest justfile, each with the comment above it as the description.
pub(crate) fn just_recipes(folder: &Path) -> Vec<(String, Option<String>)> {
    let Some(text) = upwards(folder, &["justfile", "Justfile", ".justfile"]).and_then(|path| text(&path)) else {
        return Vec::new();
    };
    let mut recipes = Vec::new();
    let mut comment: Option<String> = None;
    for line in text.lines() {
        if let Some(doc) = line.strip_prefix('#') {
            comment = Some(doc.trim().to_string());
            continue;
        }
        let name: String = line
            .trim_start_matches('@')
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let is_recipe = !line.starts_with([' ', '\t'])
            && !name.is_empty()
            && !matches!(name.as_str(), "set" | "alias" | "export" | "import" | "mod")
            && line.split_once(':').is_some_and(|(_, rest)| !rest.starts_with('='));
        if is_recipe {
            recipes.push((name, comment.take()));
        } else if !line.trim().is_empty() {
            comment = None;
        }
    }
    recipes
}

/// The packages of the nearest Cargo workspace.
pub(crate) fn cargo_packages(folder: &Path) -> Vec<String> {
    let mut names = Vec::new();
    for path in workspace_manifests(folder) {
        let table = manifest(&path);
        let name = table.get("package").and_then(|package| package.get("name")?.as_str());
        names.extend(name.map(str::to_string));
    }
    names
}

/// The binaries (`kind` `bin`) or examples of the packages of the nearest Cargo workspace.
pub(crate) fn cargo_targets(folder: &Path, kind: &str) -> Vec<String> {
    let mut names = Vec::new();
    for path in workspace_manifests(folder) {
        let Some(dir) = path.parent() else { continue };
        let table = manifest(&path);
        if let Some(targets) = table.get(kind).and_then(toml::Value::as_array) {
            names.extend(
                targets
                    .iter()
                    .filter_map(|t| t.get("name")?.as_str().map(str::to_string)),
            );
        }
        let folder = if kind == "bin" {
            dir.join("src/bin")
        } else {
            dir.join("examples")
        };
        names.extend(entries(&folder).into_iter().filter_map(|path| {
            let target = path.extension().is_some_and(|e| e == "rs") || path.join("main.rs").exists();
            target
                .then(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
                .flatten()
        }));
        if kind == "bin"
            && dir.join("src/main.rs").exists()
            && let Some(name) = table.get("package").and_then(|p| p.get("name")?.as_str())
        {
            names.push(name.to_string());
        }
    }
    names.sort();
    names.dedup();
    names
}

/// The manifests of the nearest workspace: its root's and those of the members its globs of one `*` name.
fn workspace_manifests(folder: &Path) -> Vec<PathBuf> {
    let manifests: Vec<PathBuf> = folder
        .ancestors()
        .map(|dir| dir.join("Cargo.toml"))
        .filter(|path| path.is_file())
        .collect();
    let root = manifests
        .iter()
        .find(|path| text(path).is_some_and(|text| text.contains("[workspace]")))
        .or(manifests.first());
    let Some(root) = root.cloned() else {
        return Vec::new();
    };
    let table = manifest(&root);
    let mut out = vec![root.clone()];
    let base = root.parent().map(Path::to_path_buf).unwrap_or_default();
    let members = table
        .get("workspace")
        .and_then(|w| w.get("members"))
        .and_then(toml::Value::as_array)
        .cloned()
        .unwrap_or_default();
    for member in members.iter().filter_map(toml::Value::as_str) {
        match member.strip_suffix("/*") {
            Some(parent) => {
                let packages = entries(&base.join(parent)).into_iter();
                out.extend(packages.map(|dir| dir.join("Cargo.toml")).filter(|path| path.is_file()));
            }
            None => out.push(base.join(member).join("Cargo.toml")),
        }
    }
    out.retain(|path| path.is_file());
    out.sort();
    out.dedup();
    out
}

/// The hosts of `~/.ssh/config` without wildcards, then those of `known_hosts` that are not hashed.
pub fn ssh_hosts(home: &Path) -> Vec<String> {
    let mut hosts: Vec<String> = Vec::new();
    if let Some(config) = text(&home.join(".ssh/config")) {
        for line in config.lines() {
            let line = line.trim();
            let Some(rest) = line.strip_prefix("Host ").or_else(|| line.strip_prefix("host ")) else {
                continue;
            };
            hosts.extend(
                rest.split_whitespace()
                    .filter(|h| !h.contains(['*', '?', '!']))
                    .map(str::to_string),
            );
        }
    }
    if let Some(known) = text(&home.join(".ssh/known_hosts")) {
        for line in known.lines() {
            let Some(field) = line.split_whitespace().next() else {
                continue;
            };
            if field.starts_with(['|', '@', '#']) {
                continue;
            }
            for host in field.split(',') {
                let host = host.trim_start_matches('[').split("]:").next().unwrap_or_default();
                if !host.is_empty() && !hosts.iter().any(|h| h == host) {
                    hosts.push(host.to_string());
                }
            }
        }
    }
    hosts.truncate(MOST);
    hosts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn many_branches_are_offered_without_comparing_each_with_every_other() {
        let local: Vec<(SystemTime, String)> = (0..100_000)
            .map(|n| (SystemTime::UNIX_EPOCH, format!("b{n}")))
            .collect();
        let remote: Vec<(SystemTime, String)> = (0..100_000)
            .map(|n| (SystemTime::UNIX_EPOCH, format!("origin/r{n}")))
            .collect();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send(offered(local, remote).len()));
        let names = receiver
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("offering the branches took too long");
        assert_eq!(names, MOST);
    }

    #[test]
    fn git_branches_and_remotes_come_from_the_refs_and_the_config() {
        let repo = ide_core::testing::scratch("suggest-files-git");
        std::fs::create_dir_all(repo.join(".git/refs/heads/feature")).unwrap();
        std::fs::create_dir_all(repo.join(".git/refs/remotes/origin")).unwrap();
        std::fs::write(repo.join(".git/refs/heads/main"), "x").unwrap();
        std::fs::write(repo.join(".git/refs/heads/feature/a"), "x").unwrap();
        std::fs::write(repo.join(".git/refs/remotes/origin/main"), "x").unwrap();
        std::fs::write(repo.join(".git/refs/remotes/origin/HEAD"), "x").unwrap();
        std::fs::write(
            repo.join(".git/packed-refs"),
            "# pack\nabc refs/heads/old\nabc refs/remotes/origin/gone\n",
        )
        .unwrap();
        std::fs::write(repo.join(".git/config"), "[core]\n[remote \"origin\"]\n\turl = x\n").unwrap();
        let mut branches = git_branches(&repo);
        branches.sort();
        assert_eq!(branches, ["feature/a", "main", "old", "origin/gone"]);
        assert_eq!(git_remotes(&repo), ["origin"]);
    }

    #[test]
    fn named_pipes_in_the_git_folder_give_no_names_without_waiting() {
        let repo = ide_core::testing::scratch("suggest-files-git-fifo");
        std::fs::create_dir_all(repo.join(".git/refs/heads")).unwrap();
        std::fs::write(repo.join(".git/refs/heads/main"), "x").unwrap();
        ide_core::testing::named_pipe(&repo.join(".git/packed-refs"));
        ide_core::testing::named_pipe(&repo.join(".git/config"));
        let linked = repo.join("linked");
        std::fs::create_dir_all(linked.join(".git")).unwrap();
        ide_core::testing::named_pipe(&linked.join(".git/commondir"));
        let folder = repo.to_path_buf();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || sender.send((git_branches(&folder), git_remotes(&folder), git_branches(&linked))));
        let (branches, remotes, in_linked) = receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a read waited for a writer to a named pipe");
        assert_eq!(branches, ["main"]);
        assert!(remotes.is_empty() && in_linked.is_empty());
    }

    #[test]
    fn scripts_targets_recipes_and_hosts_are_read_from_their_files() {
        let dir = ide_core::testing::scratch("suggest-files-project");
        std::fs::write(
            dir.join("package.json"),
            r#"{"scripts":{"dev":"vite","test":"vitest"}}"#,
        )
        .unwrap();
        std::fs::write(
            dir.join("Makefile"),
            "VAR := 1\n.PHONY: all\nall: build\nbuild test:\n\tcc\n%.o: %.c\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("justfile"),
            "set shell := [\"zsh\"]\n# Runs it\nrun arg:\n  echo\n@quiet:\n",
        )
        .unwrap();
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        std::fs::write(dir.join(".ssh/config"), "Host evo-1 evo-2\nHost *\n").unwrap();
        std::fs::write(
            dir.join(".ssh/known_hosts"),
            "nas,10.0.0.2 ssh-ed25519 K\n|1|hash ssh-rsa K\n[h]:2222 x\n",
        )
        .unwrap();
        let scripts: Vec<String> = package_scripts(&dir).into_iter().map(|s| s.0).collect();
        assert_eq!(scripts, ["dev", "test"]);
        assert_eq!(make_targets(&dir), ["all", "build", "test"]);
        assert_eq!(
            just_recipes(&dir),
            [
                ("run".to_string(), Some("Runs it".to_string())),
                ("quiet".to_string(), None)
            ]
        );
        assert_eq!(ssh_hosts(&dir), ["evo-1", "evo-2", "nas", "10.0.0.2", "h"]);
    }

    /// Every file source's names for `dir` as its folder and home, from a thread of its own so that a read waiting
    /// on a named pipe fails the test.
    fn all_in_time(dir: &Path) -> Vec<String> {
        let dir = dir.to_path_buf();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut names: Vec<String> = package_scripts(&dir).into_iter().map(|(name, _)| name).collect();
            names.extend(make_targets(&dir));
            names.extend(just_recipes(&dir).into_iter().map(|(name, _)| name));
            names.extend(cargo_packages(&dir));
            names.extend(cargo_targets(&dir, "bin"));
            names.extend(ssh_hosts(&dir));
            sender.send(names)
        });
        receiver
            .recv_timeout(std::time::Duration::from_secs(10))
            .expect("a read waited for a writer to a named pipe")
    }

    #[test]
    fn named_pipes_for_the_project_and_ssh_files_give_no_names_without_waiting() {
        let dir = ide_core::testing::scratch("suggest-files-fifo");
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        for name in [
            "package.json",
            "GNUmakefile",
            "justfile",
            ".ssh/config",
            ".ssh/known_hosts",
        ] {
            ide_core::testing::named_pipe(&dir.join(name));
        }
        assert!(all_in_time(&dir).is_empty());
    }

    #[test]
    fn project_and_ssh_files_that_link_to_a_device_are_refused() {
        let dir = ide_core::testing::scratch("suggest-files-zero");
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        for name in [
            "package.json",
            "Makefile",
            "justfile",
            "Cargo.toml",
            ".ssh/config",
            ".ssh/known_hosts",
        ] {
            std::os::unix::fs::symlink("/dev/zero", dir.join(name)).unwrap();
        }
        assert!(all_in_time(&dir).is_empty());
    }

    #[test]
    fn cargo_packages_and_binaries_come_from_the_workspace() {
        let dir = ide_core::testing::scratch("suggest-files-cargo");
        std::fs::create_dir_all(dir.join("crates/a/src/bin")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        std::fs::write(dir.join("crates/a/Cargo.toml"), "[package]\nname = \"alpha\"\n").unwrap();
        std::fs::write(dir.join("crates/a/src/main.rs"), "").unwrap();
        std::fs::write(dir.join("crates/a/src/bin/tool.rs"), "").unwrap();
        assert_eq!(cargo_packages(&dir.join("crates/a")), ["alpha"]);
        assert_eq!(cargo_targets(&dir, "bin"), ["alpha", "tool"]);
    }

    #[test]
    fn the_nearest_of_two_nested_cargo_workspaces_counts() {
        let dir = ide_core::testing::scratch("suggest-files-cargo-nested");
        let inner = dir.join("fuzz");
        std::fs::create_dir_all(&inner).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\n[package]\nname = \"outer\"\n").unwrap();
        std::fs::write(inner.join("Cargo.toml"), "[workspace]\n[package]\nname = \"inner\"\n").unwrap();
        assert_eq!(cargo_packages(&inner), ["inner"]);
    }
}
