//! What a path says by its name: the kind of document, and what its tab is called.

use std::path::Path;

/// Whether `path` is a Markdown document by its extension.
pub fn is_markdown(path: &Path) -> bool {
    has_extension(path, &["md", "markdown", "mdown", "mkd", "mkdn"])
}

/// Whether `path` is a page for a browser by its extension.
pub fn is_html(path: &Path) -> bool {
    has_extension(path, &["html", "htm", "xhtml"])
}

pub(crate) fn has_extension(path: &Path, known: &[&str]) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| known.contains(&e.to_ascii_lowercase().as_str()))
}

pub(crate) fn display_name(path: &Path) -> String {
    path.file_name()
        .map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_and_html_are_known_by_extension_in_any_case() {
        assert!(is_markdown(Path::new("README.MD")));
        assert!(is_markdown(Path::new("notes.mkdn")));
        assert!(!is_markdown(Path::new("md")));
        assert!(is_html(Path::new("page.XHTML")));
        assert!(!is_html(Path::new("page.html.txt")));
    }
}
