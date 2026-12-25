//! File icon themes (E543): which picture a file or a folder gets by its name.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::files;

/// One icon theme of a package, with the pictures' whole paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IconTheme {
    pub name: String,
    /// Whether it is made for a dark ground.
    pub dark: bool,
    icons: HashMap<String, PathBuf>,
    /// The icon's name for a file's whole name.
    names: HashMap<String, String>,
    /// The icon's name for the end of a file's name, which may be all of it.
    ends: HashMap<String, String>,
    folder: Pair,
    folders: HashMap<String, Pair>,
    chevron: Pair,
}

/// The pictures of something that opens and closes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Pair {
    closed: Option<PathBuf>,
    open: Option<PathBuf>,
}

impl Pair {
    /// The picture for the state, or the one of the other state where only that exists.
    fn get(&self, open: bool) -> Option<&Path> {
        let (first, second) = if open {
            (&self.open, &self.closed)
        } else {
            (&self.closed, &self.open)
        };
        first.as_deref().or(second.as_deref())
    }
}

#[derive(Deserialize)]
struct RawFamily {
    themes: Vec<RawTheme>,
}

#[derive(Deserialize)]
struct RawTheme {
    name: String,
    appearance: String,
    #[serde(default)]
    directory_icons: Option<RawPair>,
    #[serde(default)]
    named_directory_icons: HashMap<String, RawPair>,
    #[serde(default)]
    chevron_icons: Option<RawPair>,
    #[serde(default)]
    file_stems: HashMap<String, String>,
    #[serde(default)]
    file_suffixes: HashMap<String, String>,
    #[serde(default)]
    file_icons: HashMap<String, RawIcon>,
}

#[derive(Deserialize, Default)]
struct RawPair {
    collapsed: Option<String>,
    expanded: Option<String>,
}

#[derive(Deserialize)]
struct RawIcon {
    path: String,
}

/// The icon themes in `json` of the package in `root`. A picture that is no SVG in the package is left out.
pub(crate) fn read(json: &str, root: &Path) -> Result<Vec<IconTheme>, serde_json::Error> {
    let family: RawFamily = serde_json::from_str(json)?;
    Ok(family.themes.into_iter().map(|raw| theme(raw, root)).collect())
}

fn theme(raw: RawTheme, root: &Path) -> IconTheme {
    let picture = |path: &str| {
        let relative = files::inside(path)?;
        let is_svg = relative.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("svg"));
        is_svg.then(|| root.join(relative))
    };
    let pair = |raw: RawPair| Pair {
        closed: raw.collapsed.as_deref().and_then(picture),
        open: raw.expanded.as_deref().and_then(picture),
    };
    IconTheme {
        name: crate::text::clean(&raw.name),
        dark: raw.appearance == "dark",
        icons: raw
            .file_icons
            .into_iter()
            .filter_map(|(name, icon)| Some((name, picture(&icon.path)?)))
            .collect(),
        names: raw.file_stems,
        ends: raw.file_suffixes,
        folder: raw.directory_icons.map(pair).unwrap_or_default(),
        folders: raw
            .named_directory_icons
            .into_iter()
            .map(|(name, raw)| (name, pair(raw)))
            .collect(),
        chevron: raw.chevron_icons.map(pair).unwrap_or_default(),
    }
}

/// What `map` has for `name` as written, else in lower case, as packages list most names once.
fn either<'a, T>(map: &'a HashMap<String, T>, name: &str) -> Option<&'a T> {
    map.get(name).or_else(|| map.get(&name.to_lowercase()))
}

impl IconTheme {
    /// The picture of the file called `name`: by its whole name, then by the longest end of it the theme knows, as
    /// `d.ts` before `ts`; none for a file it does not know.
    pub fn file(&self, name: &str) -> Option<&Path> {
        let icon = |key: &String| self.icons.get(key).map(PathBuf::as_path);
        let ends = name.match_indices('.').map(|(at, _)| &name[at + 1..]);
        either(&self.names, name).and_then(icon).or_else(|| {
            std::iter::once(name)
                .chain(ends)
                .find_map(|end| either(&self.ends, end).and_then(icon))
        })
    }

    /// The picture the theme has for files it does not know, if any.
    pub fn any_file(&self) -> Option<&Path> {
        self.icons.get("default").map(PathBuf::as_path)
    }

    /// The picture of the folder called `name`, open or closed: its own, else the one of all folders.
    pub fn folder(&self, name: &str, open: bool) -> Option<&Path> {
        either(&self.folders, name)
            .and_then(|pair| pair.get(open))
            .or_else(|| self.folder.get(open))
    }

    /// The picture that opens and closes a folder, if the theme has one of its own.
    pub fn chevron(&self, open: bool) -> Option<&Path> {
        self.chevron.get(open)
    }
}

/// The theme of a package's `themes` for a dark or a light ground: the first made for it, else the first of all, as many
/// packages mark one theme for both.
pub fn matching(themes: &[IconTheme], dark: bool) -> Option<&IconTheme> {
    themes.iter().find(|theme| theme.dark == dark).or(themes.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    const BIRCH: &str = r#"{"name": "Birch", "author": "nobody", "themes": [
        {"name": "Birch Dark", "appearance": "dark",
         "directory_icons": {"collapsed": "./icons/folder.svg", "expanded": "./icons/folder-open.svg"},
         "named_directory_icons": {"src": {"collapsed": "./icons/src.svg", "expanded": "./icons/src-open.svg"},
                                   "docs": {"collapsed": "./icons/docs.svg", "expanded": null}},
         "chevron_icons": {"collapsed": null, "expanded": null},
         "file_stems": {"Makefile": "make", "README.md": "readme"},
         "file_suffixes": {"ts": "ts", "d.ts": "types", "md": "text", "gitignore": "git", "dockerfile": "docker",
                           "lost": "nowhere", "x.ts": "nowhere", "out": "outside", "png": "picture"},
         "file_icons": {"make": {"path": "./icons/make.svg"}, "readme": {"path": "./icons/readme.svg"},
                        "ts": {"path": "./icons/ts.svg"}, "types": {"path": "./icons/types.svg"},
                        "text": {"path": "./icons/text.svg"}, "git": {"path": "./icons/git.svg"},
                        "docker": {"path": "./icons/docker.svg"}, "picture": {"path": "./icons/picture.png"},
                        "outside": {"path": "../../outside.svg"}, "default": {"path": "icons/file.svg"}}},
        {"name": "Birch Light", "appearance": "light"}]}"#;

    fn birch() -> Vec<IconTheme> {
        read(BIRCH, Path::new("/p")).unwrap()
    }

    fn name(path: Option<&Path>) -> Option<&str> {
        path.and_then(|path| path.strip_prefix("/p/icons").ok())
            .and_then(Path::to_str)
    }

    #[test]
    fn a_file_goes_by_its_whole_name_then_by_its_longest_end() {
        let theme = &birch()[0];
        for (file, icon) in [
            ("Makefile", Some("make.svg")),
            ("README.md", Some("readme.svg")),
            ("notes.md", Some("text.svg")),
            ("a.b.d.ts", Some("types.svg")),
            ("a.ts", Some("ts.svg")),
            ("A.TS", Some("ts.svg")),
            (".gitignore", Some("git.svg")),
            ("Dockerfile", Some("docker.svg")),
            ("a.x.ts", Some("ts.svg")),
            ("a.lost", None),
            ("a.out", None),
            ("a.png", None),
            ("unknown", None),
            ("", None),
        ] {
            assert_eq!(name(theme.file(file)), icon, "{file}");
        }
        assert_eq!(name(theme.any_file()), Some("file.svg"));
    }

    #[test]
    fn a_folder_goes_by_name_and_state() {
        let theme = &birch()[0];
        assert_eq!(name(theme.folder("src", false)), Some("src.svg"));
        assert_eq!(name(theme.folder("SRC", true)), Some("src-open.svg"));
        assert_eq!(name(theme.folder("docs", true)), Some("docs.svg"), "it has no open one");
        assert_eq!(name(theme.folder("other", true)), Some("folder-open.svg"));
        assert_eq!(theme.chevron(true), None);
    }

    #[test]
    fn the_ground_chooses_the_theme() {
        let themes = birch();
        assert_eq!(matching(&themes, false).unwrap().name, "Birch Light");
        assert_eq!(matching(&themes[..1], false).unwrap().name, "Birch Dark");
        assert_eq!(matching(&[], true), None);
        assert_eq!(themes[1].file("a.ts"), None);
    }

    #[test]
    fn what_is_no_icon_theme_is_an_error() {
        assert!(read("{}", Path::new("/p")).is_err() && read("[", Path::new("/p")).is_err());
    }
}
