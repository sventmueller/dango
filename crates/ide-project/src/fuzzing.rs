//! Entry points for the fuzz targets in `fuzz/`.
#![expect(clippy::expect_used, reason = "fuzz harness: a failure is the finding")]

use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;

use crate::editorconfig::{self, IndentSize, MAX_WIDTH, Properties};

/// Reads `bytes` as an `.editorconfig` behind a first line with the path of a file below its folder, and gives that
/// file its properties as `for_file` does; a file that is not UTF-8 is left out, as reading it as text fails. No
/// width may leave the bounds the reader holds them to.
pub fn editorconfig(bytes: &[u8]) {
    let Ok(text) = std::str::from_utf8(bytes) else {
        return;
    };
    let (path, file) = text.split_once('\n').unwrap_or((text, ""));
    let mut properties = Properties::default();
    editorconfig::parse(file).apply(path, &mut properties);
    let size = match properties.indent_size {
        Some(IndentSize::Columns(n)) => Some(n),
        _ => None,
    };
    let widths = [
        size,
        properties.tab_width,
        properties.tab_columns(),
        properties.indent_columns(),
    ];
    for width in widths.into_iter().flatten() {
        assert!((1..=MAX_WIDTH).contains(&width), "a width of {width}");
    }
}

/// Writes `bytes`, split at NUL, into a project folder as its `.gitignore`, `.ignore`, `.git/info/exclude` and
/// `sub/.gitignore`, then matches the paths of the last part against the rules as the tree reads them: one per line
/// relative to the project, a folder with a trailing `/`. A path in git's folder must count as in it.
pub fn ignore_rules(bytes: &[u8]) {
    let root = project();
    let mut parts = bytes.splitn(5, |&b| b == 0);
    for file in [".gitignore", ".ignore", ".git/info/exclude", "sub/.gitignore"] {
        let rules = parts.next().unwrap_or_default();
        std::fs::write(root.join(file), rules).expect("the fuzz project is writable");
    }
    let mut rules = crate::rules::matcher(root);
    let paths = String::from_utf8_lossy(parts.next().unwrap_or_default());
    for line in paths.lines() {
        let (path, is_dir) = line.strip_suffix('/').map_or((line, false), |dir| (dir, true));
        let path = Path::new(path);
        if path.as_os_str().is_empty() || !path.components().all(|c| matches!(c, Component::Normal(_))) {
            continue;
        }
        let _ = rules.matched(path, is_dir).is_ignore();
        if path.starts_with(crate::rules::GIT_DIR) {
            assert!(crate::rules::in_git_dir(path), "{}", path.display());
        }
    }
}

/// The project folder of this process's fuzzing, with the folders its rules lie in.
fn project() -> &'static Path {
    static ROOT: OnceLock<PathBuf> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = std::env::temp_dir().join(format!("ide-project-fuzz-{}", std::process::id()));
        for folder in [".git/info", "sub"] {
            std::fs::create_dir_all(root.join(folder)).expect("a fuzz project in the temporary folder");
        }
        root.canonicalize().unwrap_or(root)
    })
}
