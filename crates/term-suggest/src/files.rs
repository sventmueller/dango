//! What the dynamic sources read from files (E16): git's refs and config, `package.json`, Makefiles, justfiles,
//! Cargo manifests and the SSH configuration. Nothing here runs a program.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use term_base::small_file::{self, Links};

/// The most names a source gives.
pub(crate) const MOST: usize = 500;

/// The longest of git's pointer files read, a worktree's `.git` or its `commondir`.
const MAX_POINTER: u64 = 4096;

/// The longest `packed-refs` or `config` read from a git folder.
const MAX_GIT_FILE: u64 = 64 << 20;

/// The longest manifest, Makefile, justfile or ssh file read.
const MAX_FILE: u64 = 16 << 20;

/// The text of a project's or the user's file, through a link as these often are; a pipe, a device or a file above
/// `MAX_FILE` gives none.
fn text(path: &Path) -> Option<String> {
    small_file::read_to_string(path, MAX_FILE, Links::Follow).ok()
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
    let dot = upwards(folder, &[".git"])?;
    let dir = if dot.is_dir() {
        dot
    } else {
        let text = small_file::read_to_string(&dot, MAX_POINTER, Links::Refuse).ok()?;
        let target = PathBuf::from(text.trim().strip_prefix("gitdir:")?.trim());
        dot.parent()?.join(target)
    };
    match small_file::read_to_string(&dir.join("commondir"), MAX_POINTER, Links::Refuse) {
        Ok(common) => Some(dir.join(common.trim())),
        Err(_) => Some(dir),
    }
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
    if let Ok(packed) = small_file::read_to_string(&dir.join("packed-refs"), MAX_GIT_FILE, Links::Refuse) {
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
    for line in packed.lines() {
        let Some((_, name)) = line.split_once(' ') else {
            continue;
        };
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
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let name = format!("{prefix}{}", entry.file_name().to_string_lossy());
        let Ok(meta) = entry.metadata() else { continue };
        if meta.is_dir() {
            refs_under(&entry.path(), &format!("{name}/"), out);
        } else if out.len() < MOST * 4 {
            out.push((meta.modified().unwrap_or(SystemTime::UNIX_EPOCH), name));
        }
    }
}

/// The remotes named in the repository's config.
pub(crate) fn git_remotes(folder: &Path) -> Vec<String> {
    let config = git_dir(folder)
        .and_then(|dir| small_file::read_to_string(&dir.join("config"), MAX_GIT_FILE, Links::Follow).ok());
    let Some(config) = config else {
        return Vec::new();
    };
    remotes_in(&config)
}

/// The remotes a repository's `config` names.
pub(crate) fn remotes_in(config: &str) -> Vec<String> {
    config
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("[remote \"")?
                .strip_suffix("\"]")
                .map(str::to_string)
        })
        .collect()
}

/// The scripts of the nearest `package.json`, each with its command as the description.
pub(crate) fn package_scripts(folder: &Path) -> Vec<(String, Option<String>)> {
    let Some(text) = upwards(folder, &["package.json"]).and_then(|path| text(&path)) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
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
    for manifest in workspace_manifests(folder) {
        if let Some(name) = text(&manifest)
            .and_then(|text| text.parse::<toml::Table>().ok())
            .and_then(|table| table.get("package")?.get("name")?.as_str().map(str::to_string))
        {
            names.push(name);
        }
    }
    names
}

/// The binaries (`kind` `bin`) or examples of the packages of the nearest Cargo workspace.
pub(crate) fn cargo_targets(folder: &Path, kind: &str) -> Vec<String> {
    let mut names = Vec::new();
    for manifest in workspace_manifests(folder) {
        let Some(dir) = manifest.parent() else { continue };
        let table = text(&manifest)
            .and_then(|text| text.parse::<toml::Table>().ok())
            .unwrap_or_default();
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
        if let Ok(entries) = std::fs::read_dir(folder) {
            names.extend(entries.flatten().filter_map(|entry| {
                let path = entry.path();
                let target = path.extension().is_some_and(|e| e == "rs") || path.join("main.rs").exists();
                target
                    .then(|| path.file_stem().map(|stem| stem.to_string_lossy().into_owned()))
                    .flatten()
            }));
        }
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
        .rev()
        .find(|path| text(path).is_some_and(|text| text.contains("[workspace]")))
        .or(manifests.first());
    let Some(root) = root.cloned() else {
        return Vec::new();
    };
    let table = text(&root)
        .and_then(|text| text.parse::<toml::Table>().ok())
        .unwrap_or_default();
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
                if let Ok(entries) = std::fs::read_dir(base.join(parent)) {
                    out.extend(
                        entries
                            .flatten()
                            .map(|e| e.path().join("Cargo.toml"))
                            .filter(|p| p.is_file()),
                    );
                }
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
        let repo = term_base::testing::scratch("suggest-files-git");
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
        let repo = term_base::testing::scratch("suggest-files-git-fifo");
        std::fs::create_dir_all(repo.join(".git/refs/heads")).unwrap();
        std::fs::write(repo.join(".git/refs/heads/main"), "x").unwrap();
        term_base::testing::named_pipe(&repo.join(".git/packed-refs"));
        term_base::testing::named_pipe(&repo.join(".git/config"));
        let linked = repo.join("linked");
        std::fs::create_dir_all(linked.join(".git")).unwrap();
        term_base::testing::named_pipe(&linked.join(".git/commondir"));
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
        let dir = term_base::testing::scratch("suggest-files-project");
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
        let dir = term_base::testing::scratch("suggest-files-fifo");
        std::fs::create_dir_all(dir.join(".ssh")).unwrap();
        for name in [
            "package.json",
            "GNUmakefile",
            "justfile",
            ".ssh/config",
            ".ssh/known_hosts",
        ] {
            term_base::testing::named_pipe(&dir.join(name));
        }
        assert!(all_in_time(&dir).is_empty());
    }

    #[test]
    fn project_and_ssh_files_that_link_to_a_device_are_refused() {
        let dir = term_base::testing::scratch("suggest-files-zero");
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
        let dir = term_base::testing::scratch("suggest-files-cargo");
        std::fs::create_dir_all(dir.join("crates/a/src/bin")).unwrap();
        std::fs::write(dir.join("Cargo.toml"), "[workspace]\nmembers = [\"crates/*\"]\n").unwrap();
        std::fs::write(dir.join("crates/a/Cargo.toml"), "[package]\nname = \"alpha\"\n").unwrap();
        std::fs::write(dir.join("crates/a/src/main.rs"), "").unwrap();
        std::fs::write(dir.join("crates/a/src/bin/tool.rs"), "").unwrap();
        assert_eq!(cargo_packages(&dir.join("crates/a")), ["alpha"]);
        assert_eq!(cargo_targets(&dir, "bin"), ["alpha", "tool"]);
    }
}
