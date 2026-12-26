//! The workspace's Rust sources parsed once with `syn`, the one layer under the static checks (`rules`, `structure`,
//! `thread-locals`) and the file list of `coverage`: each file with its syntax tree, the crate and module its `mod`
//! graph puts it in, and whether it is built into the product, only into the self-test or only into tests.

mod cfg;
mod comments;
mod host_slot;
mod index;
mod modules;
mod walk;

use std::path::{Path, PathBuf};

pub(crate) use cfg::Build;
pub(crate) use comments::{Comment, line_comments};
pub(crate) use index::Index;
pub(crate) use walk::{Cx, Hooks, line, name, walk};

/// A parsed Rust file.
pub(crate) struct Source {
    /// The path from the workspace root, with `/`.
    pub(crate) relative: String,
    pub(crate) text: String,
    pub(crate) syntax: syn::File,
    /// What the file as a whole is built into; an item inside may be built into less.
    pub(crate) build: Build,
    /// Where the `mod` graph reaches the file; `None` for a file that no crate root reaches.
    pub(crate) place: Option<Place>,
}

impl Source {
    /// The file at `relative` with the content `text`, not placed in any crate yet.
    fn parse(relative: String, text: String) -> Result<Source, String> {
        let syntax = syn::parse_file(&text).map_err(|e| {
            let at = e.span().start();
            format!(
                "{relative}:{}:{}: not Rust that syn can read: {e}",
                at.line,
                at.column + 1
            )
        })?;
        Ok(Source {
            relative,
            text,
            syntax,
            build: Build::Production,
            place: None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Place {
    /// The crate's root file, relative like `Source::relative`.
    pub(crate) krate: String,
    pub(crate) module: Vec<String>,
}

/// The parsed files of some folders of the workspace and the names their modules define.
pub(crate) struct Workspace {
    pub(crate) files: Vec<Source>,
    pub(crate) index: Index,
    /// The manifests of the crates, each its path from the workspace root and its content.
    manifests: Vec<(String, String)>,
}

impl Workspace {
    /// Every Rust file below the `folders` of `root` (`""` for all of it), parsed and placed in its crate.
    pub(crate) fn load(root: &Path, folders: &[&str]) -> Result<Workspace, String> {
        let (files, manifests) = read_folders(root, folders)?;
        Workspace::parse(files, &manifests)
    }

    /// The workspace of `load` with code appended to some of its files, each its path and the code; a path that is
    /// not among the files is an error.
    #[cfg(test)]
    pub(crate) fn load_with(root: &Path, folders: &[&str], appended: &[(&str, &str)]) -> Result<Workspace, String> {
        let (mut files, manifests) = read_folders(root, folders)?;
        for (path, code) in appended {
            let (_, text) = files
                .iter_mut()
                .find(|(relative, _)| relative == path)
                .ok_or_else(|| format!("{path}: not in the workspace"))?;
            text.push('\n');
            text.push_str(code);
        }
        Workspace::parse(files, &manifests)
    }

    /// The workspace of `files`, each its path from the workspace root and its content, with the crates that cargo's
    /// conventions and the `manifests` (path and content) give them.
    pub(crate) fn parse(files: Vec<(String, String)>, manifests: &[(String, String)]) -> Result<Workspace, String> {
        let files = files
            .into_iter()
            .map(|(relative, text)| Source::parse(relative, text))
            .collect::<Result<_, _>>()?;
        Ok(Workspace::of(files, manifests.to_vec()))
    }

    fn of(mut files: Vec<Source>, manifests: Vec<(String, String)>) -> Workspace {
        modules::place(&mut files, &manifests);
        let index = Index::build(&files);
        Workspace {
            files,
            index,
            manifests,
        }
    }

    /// This workspace, loaded from `folders`, with each of the files and manifests in `then` as it was: its path from
    /// the root and its text, `None` for one that was not there. The other files are not parsed again.
    pub(crate) fn before(self, folders: &[&str], then: Vec<(String, Option<String>)>) -> Result<Workspace, String> {
        let Workspace {
            mut files,
            mut manifests,
            ..
        } = self;
        for (path, text) in then.into_iter().filter(|(path, _)| is_loaded(folders, path)) {
            if path.ends_with(".rs") {
                files.retain(|file| file.relative != path);
                if let Some(text) = text {
                    files.push(Source::parse(path, text)?);
                }
            } else {
                manifests.retain(|(manifest, _)| *manifest != path);
                manifests.extend(text.map(|text| (path, text)));
            }
        }
        for file in &mut files {
            file.build = Build::Production;
            file.place = None;
        }
        files.sort_by(|a, b| a.relative.cmp(&b.relative));
        Ok(Workspace::of(files, manifests))
    }

    /// The file of the module above that of `source`, unless `source` is a crate's root or in no crate.
    pub(crate) fn above(&self, source: &Source) -> Option<&Source> {
        let place = source.place.as_ref()?;
        let (_, module) = place.module.split_last()?;
        self.files.iter().find(|file| {
            file.place
                .as_ref()
                .is_some_and(|above| above.krate == place.krate && above.module == module)
        })
    }

    #[cfg(test)]
    pub(crate) fn file(&self, relative: &str) -> Option<&Source> {
        self.files.iter().find(|file| file.relative == relative)
    }
}

/// The Rust files and the manifests below the `folders` of `root`, each its path from `root` and its content.
type Read = (Vec<(String, String)>, Vec<(String, String)>);

fn read_folders(root: &Path, folders: &[&str]) -> Result<Read, String> {
    let mut files = Vec::new();
    let mut manifests = vec![(
        "Cargo.toml".to_string(),
        read(&root.join("Cargo.toml")).unwrap_or_default(),
    )];
    for folder in folders {
        for path in rust_files(&root.join(folder))? {
            files.push((relative(root, &path), read(&path)?));
        }
        for path in walk_files(&root.join(folder), &|path| path.ends_with("Cargo.toml"))? {
            let manifest = relative(root, &path);
            if manifest != "Cargo.toml" {
                manifests.push((manifest, read(&path)?));
            }
        }
    }
    Ok((files, manifests))
}

/// A workspace of snippets for the checks' tests, each a path and its code.
#[cfg(test)]
pub(crate) fn snippets(files: &[(&str, &str)]) -> Workspace {
    let files = files
        .iter()
        .map(|(path, code)| ((*path).to_string(), (*code).to_string()))
        .collect();
    Workspace::parse(files, &[]).unwrap()
}

fn read(path: &Path) -> Result<String, String> {
    std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The path of `file` from `root`, with `/`.
pub(crate) fn relative(root: &Path, file: &Path) -> String {
    file.strip_prefix(root)
        .unwrap_or(file)
        .to_string_lossy()
        .replace('\\', "/")
}

/// The `.rs` files below `folder`, sorted, without build output, copied crates and hidden folders.
pub(crate) fn rust_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    walk_files(folder, &|path| path.extension().is_some_and(|e| e == "rs"))
}

/// Whether the checks pass over a folder called `name`: build output, hidden ones and `vendor`, which holds copies of
/// other projects' crates that keep their own shape.
fn is_left_out(name: &str) -> bool {
    name == "target" || name == "vendor" || name.starts_with('.')
}

/// Whether [`Workspace::load`] of `folders` reads the file or manifest at `path`.
fn is_loaded(folders: &[&str], path: &str) -> bool {
    if path == "Cargo.toml" {
        return true;
    }
    let (above, _) = path.rsplit_once('/').unwrap_or_default();
    let listed = |folder: &&str| folder.is_empty() || Path::new(path).starts_with(folder);
    folders.iter().any(listed) && !above.split('/').any(is_left_out)
}

fn walk_files(folder: &Path, keep: &dyn Fn(&Path) -> bool) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    for path in crate::files::entries(folder)? {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if path.is_dir() {
            if !is_left_out(&name) {
                files.extend(walk_files(&path, keep)?);
            }
        } else if keep(&path) {
            files.push(path);
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mod_graph_places_files_and_decides_what_they_are_built_into() {
        let ws = snippets(&[
            (
                "crates/ide-ui-x/src/lib.rs",
                "mod a;\n#[cfg(feature = \"selftest\")]\nmod a_probe;\n#[cfg(test)]\n#[path = \"a_tests.rs\"]\nmod \
                 run_tests;\nmod b { pub mod c; }\n#[cfg(any(test, feature = \"selftest\"))]\nmod d;\n\
                 #[cfg(not(test))]\nmod e;\n",
            ),
            ("crates/ide-ui-x/src/a.rs", "mod inner;\n"),
            ("crates/ide-ui-x/src/a/inner.rs", ""),
            ("crates/ide-ui-x/src/a_probe.rs", ""),
            ("crates/ide-ui-x/src/a_tests.rs", ""),
            ("crates/ide-ui-x/src/b/c.rs", ""),
            ("crates/ide-ui-x/src/d.rs", ""),
            ("crates/ide-ui-x/src/e.rs", ""),
            ("crates/ide-ui-x/src/orphan.rs", ""),
            ("crates/ide-ui-x/tests/it.rs", "mod support;\n"),
            ("crates/ide-ui-x/tests/support/mod.rs", ""),
            ("crates/ide-x-testing/src/lib.rs", "mod host;\n"),
            ("crates/ide-x-testing/src/host.rs", ""),
        ]);
        let built = |path: &str| ws.file(path).unwrap().build;
        assert_eq!(built("crates/ide-ui-x/src/a/inner.rs"), Build::Production);
        assert_eq!(built("crates/ide-ui-x/src/a_probe.rs"), Build::SelfTest);
        assert_eq!(built("crates/ide-ui-x/src/a_tests.rs"), Build::Test);
        assert_eq!(built("crates/ide-ui-x/src/b/c.rs"), Build::Production);
        assert_eq!(built("crates/ide-ui-x/src/d.rs"), Build::SelfTest);
        assert_eq!(built("crates/ide-ui-x/src/e.rs"), Build::Production);
        assert_eq!(built("crates/ide-ui-x/tests/support/mod.rs"), Build::Test);
        assert_eq!(built("crates/ide-ui-x/src/orphan.rs"), Build::Production);
        assert_eq!(built("crates/ide-x-testing/src/host.rs"), Build::Test);
        let place = ws.file("crates/ide-ui-x/src/b/c.rs").unwrap().place.clone().unwrap();
        assert_eq!(place.krate, "crates/ide-ui-x/src/lib.rs");
        assert_eq!(place.module, ["b", "c"]);
        assert!(ws.file("crates/ide-ui-x/src/orphan.rs").unwrap().place.is_none());
    }

    #[test]
    fn a_workspace_goes_back_to_the_files_it_had_and_places_them_anew() {
        let ws = snippets(&[
            ("crates/x/src/lib.rs", "#[cfg(test)]\nmod a;\nmod new;\n"),
            ("crates/x/src/a.rs", "fn a() {}\n"),
            ("crates/x/src/new.rs", "fn new() {}\n"),
        ]);
        assert_eq!(ws.file("crates/x/src/a.rs").unwrap().build, Build::Test);
        let was = |path: &str, text: &str| (path.to_string(), Some(text.to_string()));
        let then = vec![
            was("crates/x/src/lib.rs", "mod a;\nmod gone;\n"),
            was("crates/x/src/gone.rs", "fn gone() {}\n"),
            ("crates/x/src/new.rs".to_string(), None),
            was("crates/x/vendor/y.rs", "not rust"),
            was("fuzz/z.rs", "not rust"),
        ];
        let before = ws.before(&["src", "crates"], then).unwrap();
        let files: Vec<&str> = before.files.iter().map(|file| file.relative.as_str()).collect();
        assert_eq!(
            files,
            ["crates/x/src/a.rs", "crates/x/src/gone.rs", "crates/x/src/lib.rs"]
        );
        for file in &before.files {
            assert_eq!(file.build, Build::Production, "{}", file.relative);
            assert!(file.place.is_some(), "{}", file.relative);
        }
    }

    #[test]
    fn a_file_that_is_no_rust_fails_with_its_place() {
        let refused = Workspace::parse(vec![("src/a.rs".into(), "fn a( {".into())], &[])
            .err()
            .unwrap();
        assert!(refused.starts_with("src/a.rs:1:"), "{refused}");
    }

    #[test]
    fn a_manifest_names_crate_roots_beside_the_conventions() {
        let manifest = "[package]\nname = \"x\"\n\n[[bin]]\nname = \"fake\"\npath = \"tests/support/fake.rs\"\n\n\
                        [dependencies]\ny = { path = \"../y\" }\n";
        let files = vec![
            ("crates/x/tests/support/fake.rs".to_string(), "mod part;\n".to_string()),
            ("crates/x/tests/support/part.rs".to_string(), String::new()),
        ];
        let ws = Workspace::parse(files, &[("crates/x/Cargo.toml".to_string(), manifest.to_string())]).unwrap();
        let part = ws.file("crates/x/tests/support/part.rs").unwrap();
        assert_eq!(part.build, Build::Production);
        assert_eq!(part.place.as_ref().unwrap().krate, "crates/x/tests/support/fake.rs");
    }
}
