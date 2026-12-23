//! Which files there the copy takes (E210): not `.env*`, `.cargo` or `rust-analyzer.toml`, which may hold secrets,
//! name programs or turn on what a language server must not run here (E213), not what Git ignores, not what is very
//! large; but `package.json` and type declarations from `node_modules`, without which TypeScript has no types. Names
//! this Mac cannot tell apart are reported and never written.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use ignore::gitignore::{Gitignore, GitignoreBuilder};
use unicode_normalization::UnicodeNormalization;

use crate::list::Stat;

/// The budgets of a copy, from Stufe 0 and phase-12 (F26): a file of 1 MB opens within a second over a slow line, so
/// larger ones stay out and open one by one; a project beyond the file count is cut there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Budget {
    /// The largest file the copy takes unasked.
    pub file: u64,
    /// The most files.
    pub files: usize,
    /// The most bytes in all.
    pub bytes: u64,
}

impl Default for Budget {
    fn default() -> Self {
        Budget {
            file: 2 * 1024 * 1024,
            files: 100_000,
            bytes: 1024 * 1024 * 1024,
        }
    }
}

/// Why a file there stays out of the copy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// A `.env*` file, one below `.cargo` or a `rust-analyzer.toml`.
    Secret,
    /// Git ignores it.
    Ignored,
    /// It is larger than the budget's file.
    Large,
    /// The budget's count or bytes were reached before it.
    Beyond,
}

/// Whether `path` is a package file or type declaration in `node_modules`.
fn module_types(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path);
    (path.starts_with("node_modules/") || path.contains("/node_modules/"))
        && (name == "package.json" || name.ends_with(".d.ts"))
}

/// Why `path` of `stat` stays out by its name or size, if it does.
pub(crate) fn by_rule(path: &str, stat: &Stat, budget: &Budget) -> Option<Left> {
    // On a volume that ignores case a program finds `.ENV` under the name `.env`.
    let folded = folded(path);
    let (folder, name) = folded.rsplit_once('/').unwrap_or(("", &folded));
    if name.starts_with(".env") || name == "rust-analyzer.toml" || folder.split('/').any(|part| part == ".cargo") {
        return Some(Left::Secret);
    }
    (stat.is_file() && stat.size > budget.file).then_some(Left::Large)
}

/// The `.gitignore` files among `paths`, which the copy takes first to know what Git ignores (`Listing::Find`).
pub(crate) fn ignore_files<'a>(paths: impl Iterator<Item = &'a String>) -> Vec<String> {
    paths
        .filter(|path| path.rsplit('/').next() == Some(".gitignore"))
        .cloned()
        .collect()
}

/// What the `.gitignore` files of the copy at `root` ignore, each for its own folder.
pub(crate) struct Ignores(Vec<(String, Gitignore)>);

impl Ignores {
    /// The rules of the `ignore_files` at `files`, read from the copy at `root`.
    pub(crate) fn read(root: &Path, files: &[String]) -> Ignores {
        let mut rules = Vec::new();
        for file in files {
            let dir = file.rsplit_once('/').map_or("", |(dir, _)| dir).to_string();
            let mut builder = GitignoreBuilder::new(root.join(&dir));
            // The lines beside one that is no pattern still count, as they do for Git.
            if let Some(error) = builder.add(root.join(file)) {
                ide_core::diag::report("reading a .gitignore of a remote copy", error);
            }
            match builder.build() {
                Ok(ignore) => rules.push((dir, ignore)),
                Err(error) => ide_core::diag::report("reading a .gitignore of a remote copy", error),
            }
        }
        // The deepest folder's rules decide first, as Git's do.
        rules.sort_by_key(|(dir, _)| std::cmp::Reverse(dir.split('/').filter(|p| !p.is_empty()).count()));
        Ignores(rules)
    }

    /// Whether Git would ignore `path` in the copy at `root`.
    pub(crate) fn ignores(&self, root: &Path, path: &str) -> bool {
        let full = root.join(path);
        for (dir, rules) in &self.0 {
            if !dir.is_empty() && !path.starts_with(&format!("{dir}/")) {
                continue;
            }
            let found = rules.matched_path_or_any_parents(&full, false);
            if found.is_ignore() {
                return true;
            }
            if found.is_whitelist() {
                return false;
            }
        }
        false
    }
}

/// What the copy takes of `listed`, and what stays out and why; `ignored` says what Git ignores where the listing did
/// not ask Git, and `asked` names files the user wanted one by one.
pub(crate) fn choose(
    listed: &BTreeMap<String, Stat>,
    budget: &Budget,
    ignored: impl Fn(&str) -> bool,
    asked: &BTreeSet<String>,
) -> (BTreeMap<String, Stat>, BTreeMap<String, Left>) {
    let mut taken = BTreeMap::new();
    let mut left = BTreeMap::new();
    let (mut count, mut bytes) = (0usize, 0u64);
    for (path, stat) in listed {
        let wanted = asked.contains(path);
        let rule =
            by_rule(path, stat, budget).or_else(|| (!module_types(path) && ignored(path)).then_some(Left::Ignored));
        if let Some(why) = rule.filter(|_| !wanted) {
            left.insert(path.clone(), why);
            continue;
        }
        if count >= budget.files || bytes.saturating_add(stat.size) > budget.bytes {
            left.insert(path.clone(), Left::Beyond);
            continue;
        }
        count += 1;
        bytes = bytes.saturating_add(stat.size);
        taken.insert(path.clone(), *stat);
    }
    (taken, left)
}

/// How this Mac's file system compares names: without case and in one Unicode form. The way over capitals joins letters
/// whose small forms differ, such as `ſ` and `s`.
fn folded(name: &str) -> String {
    name.nfc().collect::<String>().to_uppercase().to_lowercase()
}

/// The paths of `paths` that collide with another on a file system that ignores case and Unicode forms, a folder's
/// name included: all of each such group, none written (E210).
pub(crate) fn collisions<'a>(paths: impl Iterator<Item = &'a String>) -> BTreeSet<String> {
    let paths: Vec<&String> = paths.collect();
    let mut seen: HashMap<String, String> = HashMap::new();
    let mut clashing: BTreeSet<String> = BTreeSet::new();
    for path in &paths {
        let mut prefix = String::new();
        for part in path.split('/') {
            if !prefix.is_empty() {
                prefix.push('/');
            }
            prefix.push_str(part);
            let key = folded(&prefix);
            match seen.get(&key) {
                Some(other) if *other != prefix => {
                    clashing.insert(other.clone());
                    clashing.insert(prefix.clone());
                }
                Some(_) => {}
                None => {
                    seen.insert(key, prefix.clone());
                }
            }
        }
    }
    paths
        .into_iter()
        .filter(|path| {
            clashing
                .iter()
                .any(|clash| *path == clash || path.starts_with(&format!("{clash}/")))
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(size: u64) -> Stat {
        Stat {
            inode: 1,
            ctime: 1,
            ctime_ns: 0,
            size,
            mode: 0o100_644,
        }
    }

    #[test]
    fn secrets_large_files_and_ignored_ones_stay_out_but_types_from_node_modules_come() {
        let budget = Budget::default();
        let listed: BTreeMap<String, Stat> = [
            ("src/a.rs", 10),
            (".env", 10),
            ("app/.env.local", 10),
            (".cargo/config.toml", 10),
            ("crates/x/rust-analyzer.toml", 10),
            ("big.bin", budget.file + 1),
            ("node_modules/x/index.js", 10),
            ("node_modules/x/package.json", 10),
            ("node_modules/@types/y/index.d.ts", 10),
        ]
        .into_iter()
        .map(|(path, size)| (path.to_string(), file(size)))
        .collect();
        let asked: BTreeSet<String> = ["app/.env.local".to_string()].into();
        let (taken, left) = choose(&listed, &budget, |path| path.starts_with("node_modules/"), &asked);
        let taken: Vec<&str> = taken.keys().map(String::as_str).collect();
        assert_eq!(
            taken,
            [
                "app/.env.local",
                "node_modules/@types/y/index.d.ts",
                "node_modules/x/package.json",
                "src/a.rs"
            ]
        );
        assert_eq!(left[".env"], Left::Secret);
        assert_eq!(left[".cargo/config.toml"], Left::Secret);
        assert_eq!(left["crates/x/rust-analyzer.toml"], Left::Secret);
        assert_eq!(left["big.bin"], Left::Large);
        assert_eq!(left["node_modules/x/index.js"], Left::Ignored);
    }

    #[test]
    fn secrets_stay_out_in_any_case_the_volume_takes_for_the_same_name() {
        for path in [
            ".ENV",
            "app/.Env.local",
            ".Cargo/config.toml",
            "x/.CARGO/deep/config.toml",
            "Rust-Analyzer.toml",
            "ru\u{17f}t-analyzer.toml",
        ] {
            assert_eq!(
                by_rule(path, &file(1), &Budget::default()),
                Some(Left::Secret),
                "{path}"
            );
        }
        for path in [".cargo", "cargo/config.toml", "env", "a.env"] {
            assert_eq!(by_rule(path, &file(1), &Budget::default()), None, "{path}");
        }
    }

    #[test]
    fn a_line_that_is_no_pattern_leaves_the_others_of_its_file_in_force() {
        let dir = ide_core::testing::scratch("select-ignore");
        std::fs::write(dir.join(".gitignore"), "[z-a]\n*.log\n").unwrap();
        let ignores = Ignores::read(&dir, &[".gitignore".into()]);
        assert!(ignores.ignores(&dir, "big.log"));
        assert!(!ignores.ignores(&dir, "a.rs"));
    }

    #[test]
    fn the_budget_cuts_the_count() {
        let budget = Budget {
            files: 2,
            ..Budget::default()
        };
        let listed: BTreeMap<String, Stat> = ["a", "b", "c"].iter().map(|p| (p.to_string(), file(1))).collect();
        let (taken, left) = choose(&listed, &budget, |_| false, &BTreeSet::new());
        assert_eq!(taken.len(), 2);
        assert_eq!(left["c"], Left::Beyond);
    }

    #[test]
    fn names_that_differ_only_in_case_or_unicode_form_collide_with_their_folders() {
        let paths: Vec<String> = [
            "README.md",
            "readme.md",
            "Src/a.rs",
            "src/b.rs",
            "caf\u{e9}.txt",
            "cafe\u{301}.txt",
            "ok/fine.rs",
        ]
        .iter()
        .map(|p| p.to_string())
        .collect();
        let clashing = collisions(paths.iter());
        assert_eq!(clashing.len(), 6, "{clashing:?}");
        assert!(!clashing.contains("ok/fine.rs"));
    }

    #[test]
    fn nested_gitignores_decide_deepest_first() {
        let root = ide_core::testing::scratch("copy-ignores");
        std::fs::create_dir_all(root.join("web")).unwrap();
        std::fs::write(root.join(".gitignore"), "target/\n*.log\n").unwrap();
        std::fs::write(root.join("web/.gitignore"), "!keep.log\ndist\n").unwrap();
        let files = ignore_files(["src/a.rs", ".gitignore", "web/.gitignore"].map(String::from).iter());
        let ignores = Ignores::read(&root, &files);
        assert!(ignores.ignores(&root, "target/debug/x"));
        assert!(ignores.ignores(&root, "a.log"));
        assert!(!ignores.ignores(&root, "web/keep.log"));
        assert!(ignores.ignores(&root, "web/dist/app.js"));
        assert!(!ignores.ignores(&root, "src/a.rs"));
    }
}
