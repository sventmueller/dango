//! The language folders of a package: which files a language covers and where its grammar and queries lie. Nothing here
//! runs a grammar.

use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::error::Error;
use crate::files;

/// A language a package describes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Language {
    pub name: String,
    /// The name of the grammar that parses it; a language may have none.
    pub grammar: Option<String>,
    /// The ends of the names of its files, or whole names, as `kt` or `Dockerfile`.
    pub path_suffixes: Vec<String>,
    /// A regular expression the first line of other files of it matches.
    pub first_line_pattern: Option<String>,
    /// What begins a comment to the end of the line, the one to insert first.
    pub line_comments: Vec<String>,
    pub tab_size: Option<u32>,
    /// Whether it is indented with tabs.
    pub hard_tabs: Option<bool>,
    /// Its folder with the query files, as `highlights.scm`.
    pub folder: PathBuf,
}

#[derive(Deserialize)]
struct Raw {
    name: String,
    grammar: Option<String>,
    #[serde(default)]
    path_suffixes: Vec<String>,
    first_line_pattern: Option<String>,
    #[serde(default)]
    line_comments: Vec<String>,
    tab_size: Option<u32>,
    hard_tabs: Option<bool>,
}

/// The language in the folder `relative` of the package in `root`.
pub(crate) fn read(root: &Path, relative: &Path) -> Result<Language, Error> {
    let text = files::read_text(root, &relative.join("config.toml"))?;
    let raw: Raw = toml::from_str(&text).map_err(|error| Error::Manifest(error.to_string()))?;
    Ok(Language {
        name: crate::text::clean(&raw.name),
        grammar: raw.grammar,
        path_suffixes: raw.path_suffixes,
        first_line_pattern: raw.first_line_pattern,
        line_comments: raw.line_comments,
        tab_size: raw.tab_size,
        hard_tabs: raw.hard_tabs,
        folder: root.join(relative),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ide_core::testing::scratch;

    #[test]
    fn a_language_is_read_with_what_this_crate_does_not_know() {
        let dir = scratch("extensions-language");
        let folder = Path::new("languages/birch");
        std::fs::create_dir_all(dir.join(folder)).unwrap();
        let config = "name = \"Birch\"\ngrammar = \"birch\"\npath_suffixes = [\"bi\"]\nline_comments = [\"# \"]\n\
                      tab_size = 2\nbrackets = [{ start = \"(\", end = \")\" }]\n";
        std::fs::write(dir.join(folder).join("config.toml"), config).unwrap();
        let language = read(&dir, folder).unwrap();
        assert_eq!(
            (language.name.as_str(), language.grammar.as_deref()),
            ("Birch", Some("birch"))
        );
        assert_eq!((language.tab_size, language.hard_tabs), (Some(2), None));
        assert_eq!(language.folder, dir.join(folder));
        std::fs::write(dir.join(folder).join("config.toml"), "grammar = 1").unwrap();
        assert!(matches!(read(&dir, folder), Err(Error::Manifest(_))));
    }
}
