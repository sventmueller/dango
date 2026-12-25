use std::path::PathBuf;

use super::*;

struct Made(PathBuf);

impl Made {
    fn new(root: PathBuf, id: &str, manifest: &str) -> Made {
        std::fs::create_dir_all(&root).unwrap();
        let head = format!("id = \"{id}\"\nname = \"{id}\"\nversion = \"1.0.0\"\nschema_version = 1\n");
        std::fs::write(root.join("extension.toml"), format!("{head}{manifest}")).unwrap();
        Made(root)
    }

    fn language(self, folder: &str, config: &str) -> Made {
        let folder = self.0.join("languages").join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("config.toml"), config).unwrap();
        self
    }

    fn with_code(self) -> Made {
        std::fs::write(self.0.join("extension.wasm"), b"\0asm").unwrap();
        self
    }

    fn package(self) -> Package {
        Package::read(&self.0, None).unwrap()
    }
}

const VUE: &str = r#"
[lib]
kind = "Rust"
version = "0.7.0"
[language_servers.vue]
language = "Vue"
[language_servers.vue.language_ids]
"Vue" = "vue"
"#;

fn servers_of(entry: &Entry) -> Vec<&str> {
    entry
        .servers
        .iter()
        .map(|served| served.server.server.as_str())
        .collect()
}

#[test]
fn the_longest_end_of_a_name_wins_and_then_the_first_line() {
    let dir = ide_core::testing::scratch("catalog-names");
    let package = Made::new(dir.join("a"), "alder", "")
        .language(
            "blade",
            "name = \"Blade\"\npath_suffixes = [\"blade.php\", \"Bladefile\"]",
        )
        .language("php", "name = \"Other PHP\"\npath_suffixes = [\"php\"]")
        .language(
            "script",
            "name = \"Script\"\npath_suffixes = [\"scr\"]\nfirst_line_pattern = '^#!.*\\bscript\\b'",
        )
        .package();
    let catalog = Catalog::read(&[package], Wishes::default());
    let named = |path: &str, line: Option<&str>| {
        let entry = catalog.language_of(Path::new(path), line);
        entry.map(|entry| entry.language.name.clone())
    };
    assert_eq!(named("/p/view.blade.php", None).as_deref(), Some("Blade"));
    assert_eq!(named("/p/index.PHP", None).as_deref(), Some("Other PHP"));
    assert_eq!(named("/p/bladefile", None).as_deref(), Some("Blade"));
    assert_eq!(named("/p/notphp", None), None);
    assert_eq!(
        named("/p/run", Some("#!/usr/bin/env script")).as_deref(),
        Some("Script")
    );
    assert_eq!(named("/p/run", Some("#!/bin/sh")), None);
    assert_eq!(named("/p/größe", None), None);
}

#[test]
fn servers_come_from_packages_with_code_the_languages_own_first() {
    let dir = ide_core::testing::scratch("catalog-servers");
    let vue = Made::new(dir.join("vue"), "vue", VUE)
        .language("vue", "name = \"Vue\"\npath_suffixes = [\"vue\"]")
        .with_code()
        .package();
    let helper = "[language_servers.classes]\nlanguages = [\"HTML\", \"Vue\"]\n";
    let helper = Made::new(dir.join("classes"), "classes", helper).with_code().package();
    let idle = "[language_servers.idle]\nlanguage = \"Vue\"\n";
    let idle = Made::new(dir.join("idle"), "idle", idle).package();
    let packages = [helper, idle, vue];

    let catalog = Catalog::read(&packages, Wishes::default());
    let entry = catalog.language_of(Path::new("App.vue"), None).unwrap();
    assert_eq!(servers_of(entry), ["vue", "classes"]);
    let (main, id) = entry.main().unwrap();
    assert_eq!((main.name(), id.as_str()), ("Vue", "vue"));
    let Language::Packaged(server) = &main else {
        panic!("{main:?}")
    };
    assert_eq!(catalog.package_of(server).unwrap().manifest().id.as_str(), "vue");
    assert_eq!(entry.beside()[0].0.name(), "HTML");

    let chosen = BTreeMap::from([("Vue".to_owned(), vec!["classes".to_owned()])]);
    let wishes = Wishes {
        servers: chosen,
        ..Wishes::default()
    };
    let catalog = Catalog::read(&packages, wishes);
    let entry = catalog.language_of(Path::new("App.vue"), None).unwrap();
    assert_eq!(servers_of(entry), ["classes"]);
}

#[test]
fn of_servers_that_replace_each_other_one_starts() {
    let dir = ide_core::testing::scratch("catalog-preferred");
    let manifest =
        "[language_servers.elixir-ls]\nlanguage = \"Elixir\"\n[language_servers.next-ls]\nlanguage = \"Elixir\"\n";
    let package = Made::new(dir.join("elixir"), "elixir", manifest)
        .language("elixir", "name = \"Elixir\"\npath_suffixes = [\"ex\", \"exs\"]")
        .with_code()
        .package();
    let catalog = Catalog::read(&[package], Wishes::default());
    let entry = catalog.language_of(Path::new("a.exs"), None).unwrap();
    assert_eq!(servers_of(entry), ["elixir-ls"]);
}

#[test]
fn a_language_whose_files_the_app_serves_itself_is_known_as_such() {
    let dir = ide_core::testing::scratch("catalog-built-in");
    let package = Made::new(dir.join("x"), "x", "")
        .language("rust", "name = \"Rust\"\npath_suffixes = [\"rs\"]")
        .language("gem", "name = \"Gems\"\npath_suffixes = [\"Gemfile\", \"gems\"]")
        .package();
    let catalog = Catalog::read(&[package], Wishes::default());
    let built_in: Vec<bool> = catalog.entries().iter().map(|entry| entry.is_built_in(&[])).collect();
    let names: Vec<&str> = catalog
        .entries()
        .iter()
        .map(|entry| entry.language.name.as_str())
        .collect();
    assert_eq!((names, built_in), (vec!["Gems", "Rust"], vec![false, true]));
}
