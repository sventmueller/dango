//! Who formats a file (E133, E546): the language server, Prettier, Oxfmt or Ruff, by the setting and the project's
//! configuration; for Prettier also where its program is and what an answer of `prettier --stdin-filepath` means.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use splat_i18n::t;

/// Who formats a language, as the setting `formatter` names it (E133).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FormatterChoice {
    /// The language server.
    Server,
    Prettier,
    Oxfmt,
    Ruff,
    /// A word the app does not know, kept as written; the language then follows the project's configuration.
    #[serde(untagged)]
    Other(String),
}

impl FormatterChoice {
    /// The words for a menu.
    pub fn label(&self) -> &str {
        match self {
            FormatterChoice::Server => t("Sprachserver"),
            FormatterChoice::Prettier => "Prettier",
            FormatterChoice::Oxfmt => "Oxfmt",
            FormatterChoice::Ruff => "Ruff",
            FormatterChoice::Other(word) => word,
        }
    }
}

/// Who formats a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Formatter {
    /// The language server.
    Server,
    Prettier,
    Oxfmt,
    Ruff,
}

/// The files that configure Oxfmt in a folder.
const OXFMT_CONFIGS: &[&str] = &[".oxfmtrc.json", ".oxfmtrc.jsonc", "oxfmt.config.ts", "oxfmt.config.mts"];

const CONFIG_FILES: &[&str] = &[
    ".prettierrc",
    ".prettierrc.json",
    ".prettierrc.json5",
    ".prettierrc.yaml",
    ".prettierrc.yml",
    ".prettierrc.toml",
    ".prettierrc.js",
    ".prettierrc.cjs",
    ".prettierrc.mjs",
    ".prettierrc.ts",
    ".prettierrc.cts",
    ".prettierrc.mts",
    "prettier.config.js",
    "prettier.config.cjs",
    "prettier.config.mjs",
    "prettier.config.ts",
    "prettier.config.cts",
    "prettier.config.mts",
];

/// Whether the folder `dir` configures Prettier: a configuration file, or the key `prettier` in its `package.json`.
fn configures(dir: &Path) -> bool {
    if CONFIG_FILES.iter().any(|name| dir.join(name).is_file()) {
        return true;
    }
    std::fs::read_to_string(dir.join("package.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .is_some_and(|package| package.get("prettier").is_some())
}

/// Whether `file` of the project at `root` has a Prettier configuration in its folder or one above it up to `root`.
pub fn has_config(file: &Path, root: &Path) -> bool {
    folders(file, root).any(configures)
}

/// Whether `file` of the project at `root` has an Oxfmt configuration in its folder or one above it up to `root`.
fn has_oxfmt_config(file: &Path, root: &Path) -> bool {
    folders(file, root).any(|dir| OXFMT_CONFIGS.iter().any(|name| dir.join(name).is_file()))
}

/// The folders from that of `file` up to `root`.
fn folders<'a>(file: &'a Path, root: &'a Path) -> impl Iterator<Item = &'a Path> {
    file.ancestors().skip(1).take_while(move |dir| dir.starts_with(root))
}

/// The extension of `file` in lower case.
fn extension(file: &Path) -> Option<String> {
    file.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase)
}

/// Whether Oxfmt formats files like `file`.
fn oxfmt_knows(file: &Path) -> bool {
    knows(file) || extension(file).as_deref() == Some("toml")
}

/// Whether Prettier formats files like `file` by itself, without plugins.
pub fn knows(file: &Path) -> bool {
    matches!(
        extension(file).as_deref(),
        Some(
            "js" | "jsx"
                | "mjs"
                | "cjs"
                | "ts"
                | "tsx"
                | "mts"
                | "cts"
                | "json"
                | "json5"
                | "jsonc"
                | "css"
                | "scss"
                | "less"
                | "html"
                | "htm"
                | "vue"
                | "md"
                | "markdown"
                | "mdx"
                | "yaml"
                | "yml"
                | "graphql"
                | "gql"
                | "hbs"
                | "handlebars"
        )
    )
}

/// Who formats `file` of the project at `root` in `language`: the setting `formatter` for the language decides where
/// the tool it names formats such a file. Otherwise Prettier where the project configures it, else Oxfmt where it
/// does, else Ruff for Python, Prettier for Markdown, whose server does not format, and the language server.
pub fn choose(file: &Path, root: &Path, language: &str, setting: &BTreeMap<String, FormatterChoice>) -> Formatter {
    match setting.get(language) {
        Some(FormatterChoice::Server) => return Formatter::Server,
        Some(FormatterChoice::Prettier) if knows(file) => return Formatter::Prettier,
        Some(FormatterChoice::Oxfmt) if oxfmt_knows(file) => return Formatter::Oxfmt,
        Some(FormatterChoice::Ruff) if language == PYTHON => return Formatter::Ruff,
        _ => {}
    }
    if knows(file) && has_config(file, root) {
        Formatter::Prettier
    } else if oxfmt_knows(file) && has_oxfmt_config(file, root) {
        Formatter::Oxfmt
    } else if language == PYTHON {
        Formatter::Ruff
    } else if language == MARKDOWN && knows(file) {
        Formatter::Prettier
    } else {
        Formatter::Server
    }
}

/// The names of the languages with a formatter of their own, as the setting `formatter` names them.
const PYTHON: &str = "Python";
const MARKDOWN: &str = "Markdown";

/// The program to run for `file` of the project at `root` and the folder to run it in: the nearest
/// `node_modules/.bin/prettier` from the file's folder up to `root`, run in the folder of that `node_modules` so that
/// its `.prettierignore` counts, else `prettier` on `path` run in `root`.
pub fn program(file: &Path, root: &Path, path: Option<&str>) -> Option<(PathBuf, PathBuf)> {
    let local = folders(file, root).find(|dir| dir.join("node_modules/.bin/prettier").is_file());
    if let Some(dir) = local {
        return Some((dir.join("node_modules/.bin/prettier"), dir.to_path_buf()));
    }
    path?
        .split(':')
        .map(|dir| Path::new(dir).join("prettier"))
        .find(|candidate| candidate.is_file())
        .map(|found| (found, root.to_path_buf()))
}

/// A `/bin/sh` script that formats its standard input as `prettier --stdin-filepath "$2"` does, for the file `$2` of
/// the project at `$1` on a server where the project's files are (E216): with the nearest `node_modules/.bin/prettier`
/// as [`program`] picks it, else `prettier` on the `PATH` there, which exits 127 when there is none.
pub const THERE: &str = r#"r=${1%/};f=$2;d=$(dirname "$f")
while :;do
if [ -x "$d/node_modules/.bin/prettier" ];then cd "$d"&&exec ./node_modules/.bin/prettier --stdin-filepath "$f";fi
[ "$d" = "$r" ]&&break
case $d in "$r"/*) d=$(dirname "$d");; *) break;; esac
done
command -v prettier >/dev/null 2>&1||{ echo "[error] Prettier is not installed on the server" >&2;exit 127;}
cd "$r"&&exec prettier --stdin-filepath "$f"
"#;

/// What a run of `prettier --stdin-filepath` ended with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// The formatted text; for an ignored file, the text as it was.
    Formatted(String),
    /// Prettier failed, with its message.
    Failed(String),
}

/// What exit `code`, `stdout` and `stderr` of a run mean: 0 is the formatted text, anything else, mostly 2, a failure.
pub fn outcome(code: Option<i32>, stdout: Vec<u8>, stderr: &[u8]) -> Outcome {
    match (code, String::from_utf8(stdout)) {
        (Some(0), Ok(text)) => Outcome::Formatted(text),
        (Some(0), Err(_)) => Outcome::Failed("Prettier answered with text that is not UTF-8".into()),
        _ => {
            let message = String::from_utf8_lossy(stderr);
            let first = message
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("Prettier failed");
            Outcome::Failed(first.trim().to_string())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(files: &[(&str, &str)]) -> ide_core::testing::Scratch {
        let root = ide_core::testing::scratch("prettier");
        for (path, text) in files {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root
    }

    #[test]
    fn the_formatter_setting_reads_and_writes_as_stored() {
        let stored = serde_json::json!({"typescript": "prettier", "rust": "server", "css": "biome"});
        let read: BTreeMap<String, FormatterChoice> = serde_json::from_value(stored.clone()).unwrap();
        assert_eq!(read["typescript"], FormatterChoice::Prettier);
        assert_eq!(read["rust"], FormatterChoice::Server);
        assert_eq!(read["css"], FormatterChoice::Other("biome".into()));
        assert_eq!(serde_json::to_value(&read).unwrap(), stored);
        assert!(serde_json::from_value::<FormatterChoice>(serde_json::json!(2)).is_err());
    }

    #[test]
    fn a_configured_project_formats_what_prettier_knows_with_prettier() {
        let root = project(&[(".prettierrc", "{}"), ("src/a.ts", ""), ("src/b.rs", "")]);
        let none = BTreeMap::new();
        assert_eq!(
            choose(&root.join("src/a.ts"), &root, "typescript", &none),
            Formatter::Prettier
        );
        assert_eq!(choose(&root.join("src/b.rs"), &root, "rust", &none), Formatter::Server);
        let server = BTreeMap::from([("typescript".to_string(), FormatterChoice::Server)]);
        assert_eq!(
            choose(&root.join("src/a.ts"), &root, "typescript", &server),
            Formatter::Server
        );
    }

    #[test]
    fn without_a_configuration_the_server_formats_unless_the_setting_asks_for_prettier() {
        let root = project(&[("package.json", r#"{"name":"x"}"#), ("a.css", "")]);
        let none = BTreeMap::new();
        assert_eq!(choose(&root.join("a.css"), &root, "css", &none), Formatter::Server);
        let prettier = BTreeMap::from([("css".to_string(), FormatterChoice::Prettier)]);
        assert_eq!(
            choose(&root.join("a.css"), &root, "css", &prettier),
            Formatter::Prettier
        );
        let keyed = project(&[("package.json", r#"{"prettier":{"semi":false}}"#), ("web/a.css", "")]);
        assert!(has_config(&keyed.join("web/a.css"), &keyed));
    }

    #[test]
    fn prettier_wins_over_oxfmt_unless_the_user_chose_oxfmt() {
        let root = project(&[
            (".oxfmtrc.json", "{}"),
            ("a.ts", ""),
            ("a.toml", ""),
            ("both/.prettierrc", "{}"),
        ]);
        let choice = |file: &str, language: &str, chosen: Option<FormatterChoice>| {
            let setting = chosen.map(|c| (language.to_string(), c)).into_iter().collect();
            choose(&root.join(file), &root, language, &setting)
        };
        assert_eq!(choice("a.ts", "TypeScript", None), Formatter::Oxfmt);
        assert_eq!(choice("a.toml", "TOML", None), Formatter::Oxfmt);
        assert_eq!(choice("both/a.ts", "TypeScript", None), Formatter::Prettier);
        let oxfmt = Some(FormatterChoice::Oxfmt);
        assert_eq!(choice("both/a.ts", "TypeScript", oxfmt.clone()), Formatter::Oxfmt);
        assert_eq!(choice("a.rs", "Rust", oxfmt), Formatter::Server, "it knows no Rust");
        let server = Some(FormatterChoice::Server);
        assert_eq!(choice("a.ts", "TypeScript", server), Formatter::Server);
    }

    #[test]
    fn python_and_markdown_have_a_formatter_without_a_configuration() {
        let root = project(&[("a.py", ""), ("a.md", "")]);
        let none = BTreeMap::new();
        assert_eq!(choose(&root.join("a.py"), &root, "Python", &none), Formatter::Ruff);
        assert_eq!(
            choose(&root.join("a.md"), &root, "Markdown", &none),
            Formatter::Prettier
        );
        let server = BTreeMap::from([("Python".to_string(), FormatterChoice::Server)]);
        assert_eq!(choose(&root.join("a.py"), &root, "Python", &server), Formatter::Server);
    }

    #[test]
    fn the_nearest_local_program_runs_in_the_folder_of_its_node_modules() {
        let root = project(&[
            ("node_modules/.bin/prettier", ""),
            ("apps/web/node_modules/.bin/prettier", ""),
            ("apps/web/src/a.ts", ""),
            ("apps/api/a.ts", ""),
        ]);
        let (program_web, dir_web) = program(&root.join("apps/web/src/a.ts"), &root, None).unwrap();
        assert_eq!(dir_web, root.join("apps/web"));
        assert!(program_web.ends_with("apps/web/node_modules/.bin/prettier"));
        let (_, dir_api) = program(&root.join("apps/api/a.ts"), &root, None).unwrap();
        assert_eq!(dir_api, root);
        let bare = project(&[("a.ts", ""), ("bin/prettier", "")]);
        let path = bare.join("bin").to_string_lossy().into_owned();
        assert_eq!(
            program(&bare.join("a.ts"), &bare, Some(&path)),
            Some((bare.join("bin/prettier"), bare.to_path_buf()))
        );
        assert_eq!(program(&bare.join("a.ts"), &bare, Some("/nowhere")), None);
    }

    #[test]
    fn the_script_for_a_server_takes_the_nearest_local_program_else_the_one_on_the_path() {
        let root = project(&[("apps/web/src/a.ts", ""), ("bin/prettier", "")]);
        let fake = |dir: &str, said: &str| {
            let file = root.join(dir).join("prettier");
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(&file, format!("#!/bin/sh\necho {said} \"$PWD\" \"$@\"\n")).unwrap();
            std::fs::set_permissions(&file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        };
        fake("bin", "path");
        let run = |path: &str| {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", THERE, "sh"])
                .arg(&root)
                .arg(root.join("apps/web/src/a.ts"))
                .env("PATH", path)
                .output()
                .unwrap();
            (
                out.status.code(),
                String::from_utf8_lossy(&out.stdout).trim().to_string(),
            )
        };
        let path = format!("{}:/usr/bin:/bin", root.join("bin").display());
        let file = root.join("apps/web/src/a.ts");
        assert_eq!(
            run(&path),
            (
                Some(0),
                format!("path {} --stdin-filepath {}", root.display(), file.display())
            )
        );
        fake("apps/web/node_modules/.bin", "local");
        assert_eq!(
            run(&path),
            (
                Some(0),
                format!(
                    "local {} --stdin-filepath {}",
                    root.join("apps/web").display(),
                    file.display()
                )
            )
        );
        let slashed = std::process::Command::new("/bin/sh")
            .args(["-c", THERE, "sh"])
            .arg(format!("{}/", root.display()))
            .arg(&file)
            .env("PATH", "/usr/bin:/bin")
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&slashed.stdout).starts_with("local "),
            "a root named with a slash at its end: {slashed:?}"
        );
        std::fs::remove_file(root.join("apps/web/node_modules/.bin/prettier")).unwrap();
        assert_eq!(run("/usr/bin:/bin").0, Some(127));
    }

    #[test]
    fn exit_code_two_is_a_failure_with_the_first_line_of_the_message() {
        assert_eq!(
            outcome(Some(0), b"a;\n".to_vec(), b""),
            Outcome::Formatted("a;\n".into())
        );
        assert_eq!(
            outcome(
                Some(2),
                Vec::new(),
                b"\n[error] a.ts: SyntaxError: ';' expected (1:3)\n[error] more"
            ),
            Outcome::Failed("[error] a.ts: SyntaxError: ';' expected (1:3)".into())
        );
        assert!(matches!(outcome(None, Vec::new(), b""), Outcome::Failed(_)));
    }
}
