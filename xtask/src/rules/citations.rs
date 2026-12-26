//! The citations of the project's prose (E342): CLAUDE.md, `docs/*.md` but the glossary and `xtask/*.md` may only
//! name files and symbols that exist. Checked are relative Markdown links and backticked paths under the workspace's
//! own folders, with `path::symbol` also looking for the symbol in that Rust file; globs, placeholders in angle
//! brackets and build output do not count, and a file git ignores may lie in the main checkout alone. The failures of
//! the day the rule came in are listed by document and citation in `STALE`, so that only a new one fails; `cargo xtask
//! rules --lower` drops those that hold again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use syn::visit::Visit;

use crate::git::Git;
use crate::thread_locals::INVENTORY;

/// The checked-in list of known stale citations, one `document citation` per line.
const STALE: &str = "xtask/stale-citations.txt";

/// The folders a backticked path must start with to count as a citation.
const PREFIXES: [&str; 6] = ["crates/", "src/", "xtask/", "docs/", "resources/", "tests/"];

/// The document the rule leaves out: its backticks are UI terms, not paths.
const GLOSSARY: &str = "docs/glossary.md";

#[derive(Clone, Debug, PartialEq, Eq)]
enum Cited {
    /// The target of a Markdown link, relative to the document.
    Link(String),
    /// A backticked path, relative to the workspace.
    Code(String),
}

impl Cited {
    fn text(&self) -> &str {
        match self {
            Cited::Link(text) | Cited::Code(text) => text,
        }
    }
}

/// A failing citation: the document, relative to the workspace, and the citation as written.
type Failure = (String, String);

pub(super) fn check(root: &Path) -> Result<String, Vec<String>> {
    let (checked, failures) = failures(root).map_err(|why| vec![why])?;
    let listed = crate::files::read_to_string(root.join(STALE)).map_err(|why| vec![why])?;
    let problems = judge(&failures, &listed);
    if !problems.is_empty() {
        return Err(problems);
    }
    Ok(format!(
        "{checked} citations in the docs hold but the {} listed in {STALE}",
        failures.len()
    ))
}

/// Takes the citations that hold again, or whose document is gone, off `STALE` and returns how many there were.
pub(super) fn drop_held(root: &Path) -> Result<usize, String> {
    let (_, failures) = failures(root)?;
    let listed = crate::files::read_to_string(root.join(STALE))?;
    let docs = listed.lines().filter_map(entry).map(|(doc, _)| doc);
    let unread = kept_in_main(root, docs.filter(|doc| !root.join(doc).exists()).collect())?;
    let left = without_held(&failures, &unread, &listed);
    let dropped = listed.lines().count() - left.lines().count();
    if dropped > 0 {
        crate::files::write(root.join(STALE), left)?;
    }
    Ok(dropped)
}

/// How many citations the documents below `root` hold, and those that fail with the reason.
fn failures(root: &Path) -> Result<(usize, BTreeMap<Failure, String>), String> {
    let mut failures = BTreeMap::new();
    let mut absent = Vec::new();
    let mut checked = 0;
    for doc in documents(root)? {
        let mut text = crate::files::read_to_string(root.join(&doc))?;
        if doc == INVENTORY {
            // Its rows are the inventory's own business, which may be behind the code.
            text = text
                .lines()
                .filter(|line| !line.starts_with('|'))
                .fold(String::new(), |all, line| all + line + "\n");
        }
        for cited in citations(&text) {
            checked += 1;
            if let Some(why) = broken(root, &doc, &cited) {
                let failure = (doc.clone(), cited.text().to_string());
                let path = target(&doc, &cited).map(|(path, _)| path);
                if let Some(path) = path.filter(|path| !root.join(path).exists()) {
                    absent.push((path.display().to_string(), failure.clone()));
                }
                failures.insert(failure, why);
            }
        }
    }
    let kept = kept_in_main(root, absent.iter().map(|(path, _)| path.clone()).collect())?;
    for (_, failure) in absent.iter().filter(|(path, _)| kept.contains(path)) {
        failures.remove(failure);
    }
    Ok((checked, failures))
}

/// Those of `paths`, relative to the checkout at `root`, that git ignores and the main checkout has, as a worktree gets
/// no copy of them.
fn kept_in_main(root: &Path, mut paths: BTreeSet<String>) -> Result<BTreeSet<String>, String> {
    paths.retain(|path| !path.starts_with(".."));
    if paths.is_empty() {
        return Ok(paths);
    }
    let git = |args: &[&str], paths: &BTreeSet<String>| {
        let output = Git::at(root).command(args).args(paths).output();
        let output = output.map_err(|e| format!("git {}: {e}", args.join(" ")))?;
        // `check-ignore` exits with 1 when git ignores none of the paths.
        if !matches!(output.status.code(), Some(0 | 1)) {
            let said = String::from_utf8_lossy(&output.stderr);
            return Err(format!("git {}: {}", args.join(" "), said.trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    };
    let shared = git(
        &["rev-parse", "--path-format=absolute", "--git-common-dir"],
        &BTreeSet::new(),
    )?;
    let main = Path::new(shared.trim()).parent().unwrap_or(root);
    let ignored = git(&["check-ignore", "--"], &paths)?;
    let kept = ignored.lines().filter(|path| main.join(path).exists());
    Ok(kept.map(str::to_string).collect())
}

/// The documents the rule reads, relative to the workspace; those missing in this checkout are left out.
fn documents(root: &Path) -> Result<Vec<String>, String> {
    let mut docs = Vec::new();
    if root.join("CLAUDE.md").is_file() {
        docs.push("CLAUDE.md".to_string());
    }
    for folder in ["docs", "xtask"] {
        let names = crate::files::entries(&root.join(folder))?;
        let names = names
            .iter()
            .filter_map(|path| path.file_name()?.to_str())
            .filter(|name| name.ends_with(".md"))
            .map(|name| format!("{folder}/{name}"))
            .filter(|path| path != GLOSSARY);
        docs.extend(names);
    }
    Ok(docs)
}

/// The entry of `line` in the list; none for a blank line and a `#` comment.
fn entry(line: &str) -> Option<Failure> {
    let (doc, cited) = line.trim().split_once(' ')?;
    (!doc.starts_with('#')).then(|| (doc.to_string(), cited.trim().to_string()))
}

/// The problems of the `failures` that the list `listed` does not name.
fn judge(failures: &BTreeMap<Failure, String>, listed: &str) -> Vec<String> {
    let listed: BTreeSet<Failure> = listed.lines().filter_map(entry).collect();
    let new = failures.iter().filter(|(failure, _)| !listed.contains(*failure));
    new.map(|((doc, cited), why)| format!("{doc}: `{cited}` {why}; correct the citation (E342)"))
        .collect()
}

/// The list `listed` without the entries that are no `failures`, but with those of the documents `unread` here.
fn without_held(failures: &BTreeMap<Failure, String>, unread: &BTreeSet<String>, listed: &str) -> String {
    let left = listed
        .lines()
        .filter(|line| entry(line).is_none_or(|entry| unread.contains(&entry.0) || failures.contains_key(&entry)));
    left.map(|line| format!("{line}\n")).collect()
}

/// The citations in the Markdown `text`, outside fenced code blocks.
fn citations(text: &str) -> Vec<Cited> {
    let mut found = Vec::new();
    let mut fence: Option<&str> = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        if let Some(open) = fence {
            if trimmed.starts_with(open) {
                fence = None;
            }
            continue;
        }
        if let Some(open) = ["```", "~~~"].into_iter().find(|open| trimmed.starts_with(open)) {
            fence = Some(open);
            continue;
        }
        let (prose, spans) = code_spans(line);
        found.extend(spans.into_iter().filter(|span| is_path(span)).map(Cited::Code));
        found.extend(links(&prose).into_iter().map(Cited::Link));
    }
    found
}

/// The line without its code spans, and the trimmed contents of those spans.
fn code_spans(line: &str) -> (String, Vec<String>) {
    let mut prose = String::new();
    let mut spans = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        prose.push_str(&rest[..start]);
        let ticks = rest[start..].chars().take_while(|&c| c == '`').count();
        let after = &rest[start + ticks..];
        let Some(close) = closing(after, ticks) else {
            prose.push_str(&rest[start..]);
            rest = "";
            break;
        };
        spans.push(after[..close].trim().to_string());
        rest = &after[close + ticks..];
    }
    prose.push_str(rest);
    (prose, spans)
}

/// Where in `text` the next run of exactly `ticks` backticks starts.
fn closing(text: &str, ticks: usize) -> Option<usize> {
    let mut from = 0;
    while let Some(at) = text[from..].find('`') {
        let start = from + at;
        let run = text[start..].chars().take_while(|&c| c == '`').count();
        if run == ticks {
            return Some(start);
        }
        from = start + run;
    }
    None
}

fn is_path(span: &str) -> bool {
    PREFIXES.iter().any(|prefix| span.starts_with(prefix))
}

/// The targets of the inline links and link definitions in `prose`.
fn links(prose: &str) -> Vec<String> {
    let mut targets = Vec::new();
    if let Some(rest) = prose.trim_start().strip_prefix('[')
        && let Some((_, target)) = rest.split_once("]:")
        && let Some(target) = target.split_whitespace().next()
    {
        targets.push(target.to_string());
    }
    let mut rest = prose;
    while let Some(at) = rest.find("](") {
        let after = &rest[at + 2..];
        let end = after.find(')').unwrap_or(after.len());
        if let Some(target) = after[..end].split_whitespace().next() {
            targets.push(target.to_string());
        }
        rest = &after[end..];
    }
    targets
}

/// The path and symbol `cited` in `doc` names, unless the rule leaves it out.
fn target(doc: &str, cited: &Cited) -> Option<(PathBuf, Option<String>)> {
    match cited {
        Cited::Link(target) => Some((link_path(doc, target)?, None)),
        Cited::Code(span) => code_path(span),
    }
}

/// Why `cited` in `doc` does not hold, or `None` if it does or the rule leaves it out.
fn broken(root: &Path, doc: &str, cited: &Cited) -> Option<String> {
    let (path, symbol) = target(doc, cited)?;
    if path.starts_with("target") {
        return None;
    }
    let file = root.join(&path);
    if !file.exists() {
        return Some(format!("names {}, which does not exist", path.display()));
    }
    let symbol = symbol.filter(|_| file.extension().is_some_and(|e| e == "rs"))?;
    let text = std::fs::read_to_string(&file).ok()?;
    let Ok(names) = names(&text) else {
        return Some(format!("names {}, which does not parse", path.display()));
    };
    let missing: Vec<&str> = symbol.split("::").filter(|part| !names.contains(*part)).collect();
    (!missing.is_empty()).then(|| {
        format!(
            "names {} in {}, which does not define it",
            missing.join("::"),
            path.display()
        )
    })
}

/// Whether `text` is a glob or holds a placeholder, which name no one file.
fn is_pattern(text: &str) -> bool {
    text.contains(['*', '?', '{', '<'])
}

/// The workspace path a link `target` in `doc` leads to, unless it leaves the files or the rule leaves it out.
fn link_path(doc: &str, target: &str) -> Option<PathBuf> {
    let target = target.split('#').next()?;
    let scheme = target.split_once(':').is_some_and(|(scheme, _)| {
        !scheme.is_empty() && scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+.-".contains(c))
    });
    if target.is_empty() || target.starts_with('/') || scheme || is_pattern(target) {
        return None;
    }
    let base = Path::new(doc).parent().unwrap_or(Path::new(""));
    Some(normal(&base.join(target)))
}

/// The path and symbol of a backticked path `span`, without a line suffix such as `:12` or `:3-9`.
fn code_path(span: &str) -> Option<(PathBuf, Option<String>)> {
    let token = span.split_whitespace().next()?;
    if is_pattern(token) {
        return None;
    }
    let (path, symbol) = match token.split_once("::") {
        Some((path, symbol)) => (path, Some(symbol.trim_end_matches("()").to_string())),
        None => (token, None),
    };
    let path = match path.find(':') {
        Some(at) if path[at + 1..].starts_with(|c: char| c.is_ascii_digit()) => &path[..at],
        _ => path,
    };
    Some((normal(Path::new(path)), symbol.filter(|s| !s.is_empty())))
}

/// `path` with `.` and `..` resolved without the file system.
fn normal(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir if out.file_name().is_some() => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// The names the Rust source `text` defines: items, macros, methods and associated items, and enum variants.
fn names(text: &str) -> syn::Result<BTreeSet<String>> {
    let file = syn::parse_file(text)?;
    let mut names = Names::default();
    names.visit_file(&file);
    Ok(names.0)
}

#[derive(Default)]
struct Names(BTreeSet<String>);

impl Names {
    fn add(&mut self, ident: &syn::Ident) {
        self.0.insert(ident.to_string());
    }
}

impl<'ast> Visit<'ast> for Names {
    fn visit_item(&mut self, item: &'ast syn::Item) {
        use syn::Item;
        let ident = match item {
            Item::Fn(i) => Some(&i.sig.ident),
            Item::Struct(i) => Some(&i.ident),
            Item::Enum(i) => Some(&i.ident),
            Item::Union(i) => Some(&i.ident),
            Item::Trait(i) => Some(&i.ident),
            Item::TraitAlias(i) => Some(&i.ident),
            Item::Const(i) => Some(&i.ident),
            Item::Static(i) => Some(&i.ident),
            Item::Type(i) => Some(&i.ident),
            Item::Mod(i) => Some(&i.ident),
            Item::Macro(i) => i.ident.as_ref(),
            _ => None,
        };
        if let Some(ident) = ident {
            self.add(ident);
        }
        syn::visit::visit_item(self, item);
    }

    fn visit_variant(&mut self, variant: &'ast syn::Variant) {
        self.add(&variant.ident);
        syn::visit::visit_variant(self, variant);
    }

    fn visit_impl_item(&mut self, item: &'ast syn::ImplItem) {
        match item {
            syn::ImplItem::Fn(i) => self.add(&i.sig.ident),
            syn::ImplItem::Const(i) => self.add(&i.ident),
            syn::ImplItem::Type(i) => self.add(&i.ident),
            _ => {}
        }
        syn::visit::visit_impl_item(self, item);
    }

    fn visit_trait_item(&mut self, item: &'ast syn::TraitItem) {
        match item {
            syn::TraitItem::Fn(i) => self.add(&i.sig.ident),
            syn::TraitItem::Const(i) => self.add(&i.ident),
            syn::TraitItem::Type(i) => self.add(&i.ident),
            _ => {}
        }
        syn::visit::visit_trait_item(self, item);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_and_backticked_paths_are_citations_code_blocks_are_not() {
        let text = "See [plan](docs/plan.md#e1) and `src/main.rs:12`, `cargo test` and `crates/a/src/lib.rs::f`.\n\
                    [ref]: ../xtask/x.md \"title\"\n\
                    ```\n[no](gone.md) `src/gone.rs`\n```\n\
                    A `[x](inside.md)` span and ``src/two.rs`` with [web](https://example.com).\n";
        assert_eq!(
            citations(text),
            vec![
                Cited::Code("src/main.rs:12".into()),
                Cited::Code("crates/a/src/lib.rs::f".into()),
                Cited::Link("docs/plan.md#e1".into()),
                Cited::Link("../xtask/x.md".into()),
                Cited::Code("src/two.rs".into()),
                Cited::Link("https://example.com".into()),
            ]
        );
    }

    #[test]
    fn links_resolve_against_their_document_and_leave_out_web_anchors_and_patterns() {
        assert_eq!(link_path("docs/a.md", "b.md#x"), Some(PathBuf::from("docs/b.md")));
        assert_eq!(
            link_path("docs/a.md", "../xtask/t.md"),
            Some(PathBuf::from("xtask/t.md"))
        );
        assert_eq!(
            link_path("CLAUDE.md", "docs/plan.md"),
            Some(PathBuf::from("docs/plan.md"))
        );
        for target in [
            "#e1",
            "https://x.org/a",
            "file:///x",
            "mailto:a@b",
            "/abs.md",
            "docs/*.md",
            "<name>.md",
        ] {
            assert_eq!(link_path("docs/a.md", target), None, "{target}");
        }
    }

    #[test]
    fn backticked_paths_lose_line_suffixes_and_split_off_symbols() {
        assert_eq!(code_path("src/a.rs:12-15"), Some((PathBuf::from("src/a.rs"), None)));
        assert_eq!(code_path("src/a.rs:85–109"), Some((PathBuf::from("src/a.rs"), None)));
        assert_eq!(
            code_path("src/a.rs::Ctx::get()"),
            Some((PathBuf::from("src/a.rs"), Some("Ctx::get".into())))
        );
        assert_eq!(code_path("src/ more words"), Some((PathBuf::from("src"), None)));
        for span in [
            "crates/ide-*",
            "src/selftest*",
            "crates/term-{ui,base}/src",
            "resources/<lang>.lproj/x",
            "docs/phase-?.md",
        ] {
            assert_eq!(code_path(span), None, "{span}");
        }
    }

    #[test]
    fn symbols_are_items_methods_variants_and_macros() {
        let names = names(
            "mod m { pub fn inner() {} }\nstruct S;\nimpl S { fn method(&self) {} const C: u8 = 0; }\n\
             enum E { A, B(u8) }\ntrait T { fn required(); type Out; }\nmacro_rules! mac { () => {} }\n\
             static X: u8 = 0;\ntype Alias = u8;\n",
        )
        .unwrap();
        for name in [
            "m", "inner", "S", "method", "C", "E", "A", "B", "T", "required", "Out", "mac", "X", "Alias",
        ] {
            assert!(names.contains(name), "{name} missing in {names:?}");
        }
        assert!(!names.contains("self") && !names.contains("u8"));
    }

    #[test]
    fn a_missing_file_or_symbol_breaks_targets_do_not() {
        let root = std::env::temp_dir().join(format!("xtask-citations-{}", std::process::id()));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/a.rs"), "pub fn here() {}\n").unwrap();
        let code = |span: &str| broken(&root, "docs/x.md", &Cited::Code(span.into()));
        assert_eq!(code("src/a.rs:3"), None);
        assert_eq!(code("src/a.rs::here"), None);
        assert!(code("src/a.rs::gone").unwrap().contains("gone in src/a.rs"));
        assert!(code("src/b.rs").unwrap().contains("src/b.rs, which does not exist"));
        assert_eq!(broken(&root, "docs/x.md", &Cited::Link("../target/x.md".into())), None);
        assert!(broken(&root, "docs/x.md", &Cited::Link("../src/c.rs".into())).is_some());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_failure_passes_while_it_is_listed_and_leaves_the_list_once_it_holds() {
        let listed = "# known\n\ndocs/a.md src/old.rs\ndocs/a.md src/fixed.rs\n";
        let failure = |cited: &str| (("docs/a.md".to_string(), cited.to_string()), format!("names {cited}"));
        let failures = BTreeMap::from([failure("src/old.rs"), failure("src/new.rs")]);
        assert_eq!(
            judge(&failures, listed),
            ["docs/a.md: `src/new.rs` names src/new.rs; correct the citation (E342)"]
        );
        assert_eq!(
            without_held(&failures, &BTreeSet::new(), listed),
            "# known\n\ndocs/a.md src/old.rs\n"
        );
        let unread = BTreeSet::from(["docs/a.md".to_string()]);
        assert_eq!(without_held(&failures, &unread, listed), listed);
    }

    #[test]
    fn a_worktree_takes_an_ignored_file_of_the_main_checkout_for_there() {
        let scratch = std::env::temp_dir().join(format!("xtask-citations-main-{}", std::process::id()));
        let (main, worktree) = (scratch.join("main"), scratch.join("worktree"));
        std::fs::create_dir_all(main.join("docs")).unwrap();
        let git = |args: &[&str]| {
            let identity = ["-c", "user.name=x", "-c", "user.email=x@example.com"];
            let done = Git::at(&main).command(&identity).args(args).output().unwrap();
            assert!(done.status.success(), "{args:?}: {done:?}");
        };
        std::fs::write(main.join(".gitignore"), "/docs/*\n!/docs/plan.md\n").unwrap();
        std::fs::write(main.join("docs/plan.md"), "plan").unwrap();
        std::fs::write(main.join("docs/own.md"), "own").unwrap();
        git(&["init", "-q"]);
        git(&["add", "."]);
        git(&["commit", "-qm", "x"]);
        git(&["worktree", "add", "-q", "../worktree"]);
        std::fs::remove_file(worktree.join("docs/plan.md")).unwrap();
        let paths = ["docs/own.md", "docs/plan.md", "docs/gone.md", "../x.md"].map(str::to_string);
        let kept = kept_in_main(&worktree, paths.clone().into());
        assert_eq!(kept.unwrap(), BTreeSet::from(["docs/own.md".to_string()]));
        std::fs::remove_dir_all(&scratch).unwrap();
    }

    #[test]
    fn the_docs_as_they_are_pass() {
        let problems = check(&crate::root()).err().unwrap_or_default();
        assert!(problems.is_empty(), "{}", problems.join("\n"));
    }

    #[test]
    fn citations_planted_in_a_real_document_fail() {
        let root = crate::root();
        let text = std::fs::read_to_string(root.join("CLAUDE.md")).unwrap()
            + "\nSee `src/control_gone.rs` and `src/main.rs::control_missing`.\n";
        let cited = citations(&text);
        assert!(cited.len() > 2, "the rule sees no citation of CLAUDE.md");
        let broken: Vec<String> = cited.iter().filter_map(|c| broken(&root, "CLAUDE.md", c)).collect();
        assert_eq!(
            broken,
            [
                "names src/control_gone.rs, which does not exist",
                "names control_missing in src/main.rs, which does not define it",
            ]
        );
    }
}
