//! The languages snippets are for: by the names editors give their snippet files, by a snippet's `scope`, and
//! by the file being edited.

use std::path::Path;

/// A language by the id the language server protocol and VS Code have for it, such as `shellscript`, or by its name in
/// lower case where they have none.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Language(String);

/// The names that are not the id itself: packages name a file after the language's name in lower case, VS Code and its
/// packages after the id, and some packages after an extension.
const NAMES: &[(&str, &str)] = &[
    ("bash", "shellscript"),
    ("c#", "csharp"),
    ("c++", "cpp"),
    ("cs", "csharp"),
    ("docker", "dockerfile"),
    ("go mod", "go.mod"),
    ("go work", "go.work"),
    ("golang", "go"),
    ("gomod", "go.mod"),
    ("gowork", "go.work"),
    ("htm", "html"),
    ("js", "javascript"),
    ("json with comments", "jsonc"),
    ("jsx", "javascriptreact"),
    ("kt", "kotlin"),
    ("kts", "kotlin"),
    ("make", "makefile"),
    ("md", "markdown"),
    ("objc", "objective-c"),
    ("objective c", "objective-c"),
    ("objective-c++", "objective-cpp"),
    ("objectivec", "objective-c"),
    ("plain text", "plaintext"),
    ("py", "python"),
    ("rb", "ruby"),
    ("rs", "rust"),
    ("sh", "shellscript"),
    ("shell", "shellscript"),
    ("shell script", "shellscript"),
    ("tex", "latex"),
    ("text", "plaintext"),
    ("ts", "typescript"),
    ("tsx", "typescriptreact"),
    ("txt", "plaintext"),
    ("yml", "yaml"),
    ("zsh", "shellscript"),
];

/// Extensions of XML formats, which the editor colours as HTML.
const XML: &[&str] = &["csproj", "plist", "svg", "xml"];

/// Files named after their language as a whole.
const FILES: &[&str] = &["dockerfile", "makefile"];

const PLAIN: &str = "plaintext";

impl Language {
    /// The language called `name`, in any case: an id, a name packages use or a common short form. One nobody listed is a
    /// language of its own, for a server or a package the app does not know.
    pub fn named(name: &str) -> Language {
        // Packages leave path separators out of their file names too.
        let name = name.trim().to_lowercase().replace(['/', '\\', '\0'], "");
        let id = NAMES
            .iter()
            .find(|(known, _)| *known == name)
            .map_or(name.as_str(), |(_, id)| id);
        Language(if id.trim_matches('.').is_empty() { PLAIN } else { id }.to_string())
    }

    /// The language of the file at `path`, which the editor or a server calls `known`; plain text without either.
    pub fn of_file(path: Option<&Path>, known: Option<&str>) -> Language {
        let lower = |part: Option<&std::ffi::OsStr>| part.map(|p| p.to_string_lossy().to_lowercase());
        let extension = path.and_then(|p| lower(p.extension()));
        if extension.as_deref().is_some_and(|e| XML.contains(&e)) {
            return Language("xml".to_string());
        }
        if let Some(known) = known {
            return Language::named(known);
        }
        let file = path.and_then(|p| lower(p.file_name()));
        let whole = file.filter(|name| FILES.contains(&name.as_str()));
        Language::named(&whole.or(extension).unwrap_or_default())
    }

    /// Its id, such as `shellscript`.
    pub fn id(&self) -> &str {
        &self.0
    }

    /// What its file is called in the folder of the user's own snippets, without an extension.
    pub(crate) fn file_stem(&self) -> &str {
        match self.0.as_str() {
            "javascriptreact" => "jsx",
            "typescriptreact" => "tsx",
            id => id,
        }
    }

    /// Whether snippets for `other` serve its files: its own, and those of the language it extends.
    pub(crate) fn takes(&self, other: &Language) -> bool {
        let extended = match self.0.as_str() {
            "javascriptreact" => "javascript",
            "typescriptreact" => "typescript",
            "jsonc" => "json",
            _ => return self == other,
        };
        self == other || other.0 == extended
    }

    /// The marker of a line comment and those around a block comment, empty where the language has none.
    pub(crate) fn comments(&self) -> (&'static str, &'static str, &'static str) {
        match self.0.as_str() {
            "c" | "cpp" | "csharp" | "go" | "java" | "javascript" | "javascriptreact" | "json" | "jsonc" | "kotlin"
            | "less" | "objective-c" | "objective-cpp" | "php" | "rust" | "scss" | "swift" | "typescript"
            | "typescriptreact" => ("//", "/*", "*/"),
            "go.mod" | "go.work" => ("//", "", ""),
            "python" => ("#", "\"\"\"", "\"\"\""),
            "ruby" => ("#", "=begin", "=end"),
            "dockerfile" | "elixir" | "makefile" | "perl" | "r" | "shellscript" | "toml" | "yaml" => ("#", "", ""),
            "css" => ("", "/*", "*/"),
            "html" | "markdown" | "vue" | "xml" => ("", "<!--", "-->"),
            "lua" => ("--", "--[[", "]]"),
            "sql" => ("--", "/*", "*/"),
            "latex" => ("%", "", ""),
            "mermaid" => ("%%", "", ""),
            _ => ("", "", ""),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(path: &str, known: Option<&str>) -> String {
        Language::of_file(Some(Path::new(path)), known).0
    }

    #[test]
    fn zeds_file_names_and_vs_codes_ids_name_the_same_languages() {
        for (name, id) in [
            ("Shell Script", "shellscript"),
            ("c++", "cpp"),
            ("c#", "csharp"),
            ("csharp", "csharp"),
            ("tsx", "typescriptreact"),
            ("go mod", "go.mod"),
            ("rust", "rust"),
            ("PL/X", "plx"),
            ("gleam", "gleam"),
        ] {
            assert_eq!(Language::named(name).id(), id, "{name}");
        }
    }

    #[test]
    fn the_table_is_sorted_and_leads_to_ids() {
        assert!(NAMES.is_sorted());
        for (_, id) in NAMES {
            assert_eq!(Language::named(id).id(), *id);
        }
    }

    #[test]
    fn a_file_goes_by_what_is_known_of_it_then_by_its_name() {
        assert_eq!(of("a.jsx", Some("javascriptreact")), "javascriptreact");
        assert_eq!(of("run", Some("bash")), "shellscript");
        assert_eq!(of("icon.SVG", Some("html")), "xml");
        assert_eq!(of("Dockerfile", None), "dockerfile");
        assert_eq!(of("main.gleam", None), "gleam");
        assert_eq!(of("LICENSE", None), "plaintext");
        assert_eq!(of("notes.txt", None), "plaintext");
        assert_eq!(Language::of_file(None, None).id(), "plaintext");
    }

    #[test]
    fn jsx_and_tsx_take_the_snippets_of_the_language_they_extend_but_not_the_reverse() {
        let [js, jsx, ts, tsx] = ["javascript", "jsx", "typescript", "tsx"].map(Language::named);
        assert!(jsx.takes(&js) && jsx.takes(&jsx) && tsx.takes(&ts));
        assert!(!js.takes(&jsx) && !tsx.takes(&js) && !ts.takes(&tsx));
    }

    #[test]
    fn a_name_never_leads_out_of_the_folder() {
        for name in ["../../x", "..", "", "/", "a\0b"] {
            let stem = Language::named(name).file_stem().to_string();
            assert!(
                !stem.contains(['/', '\0']) && !stem.trim_matches('.').is_empty(),
                "{name:?} → {stem:?}"
            );
        }
    }
}
