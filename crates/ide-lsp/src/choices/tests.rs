use std::fs;

use super::*;

fn project(files: &[(&str, &str)]) -> ide_core::testing::Scratch {
    let root = ide_core::testing::scratch("companions");
    for (path, text) in files {
        let file = root.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, text).unwrap();
    }
    root
}

fn choosing(language: &Language, checker: Option<CheckerChoice>, formatter: Option<FormatterChoice>) -> Choices {
    let name = language.name().to_string();
    Choices {
        emmet: false,
        checkers: checker.map(|choice| (name.clone(), choice)).into_iter().collect(),
        formatters: formatter.map(|choice| (name, choice)).into_iter().collect(),
    }
}

#[test]
fn eslint_joins_scripts_of_projects_that_use_it_and_emmet_markup_and_styles() {
    let root = project(&[("web/package.json", r#"{"devDependencies":{"eslint":"^9"}}"#)]);
    let emmet = Choices {
        emmet: true,
        ..Choices::default()
    };
    let of = |file: &str, choices: &Choices| companions(&root.join(file), &root, choices);
    assert_eq!(of("web/a.tsx", &emmet), [Language::Eslint, Language::Emmet]);
    assert_eq!(of("web/a.tsx", &Choices::default()), [Language::Eslint]);
    assert_eq!(of("plain/b.ts", &emmet), []);
    assert_eq!(of("page.html", &emmet), [Language::Emmet]);
    assert!(Language::Eslint.is_companion() && !Language::Rust.is_companion());
}

#[test]
fn both_linters_run_where_both_are_configured_and_only_the_chosen_one_otherwise() {
    let root = project(&[("eslint.config.js", ""), (".oxlintrc.json", "{}")]);
    let file = root.join("src/a.ts");
    let with = |choice| companions(&file, &root, &choosing(&Language::TypeScript, choice, None));
    assert_eq!(with(None), [Language::Eslint, Language::Oxlint]);
    assert_eq!(with(Some(CheckerChoice::Oxlint)), [Language::Oxlint]);
    assert_eq!(with(Some(CheckerChoice::Eslint)), [Language::Eslint]);
    assert_eq!(with(Some(CheckerChoice::Off)), []);
    let unknown = [CheckerChoice::Other("biome".into()), CheckerChoice::Clippy];
    for choice in unknown {
        assert_eq!(with(Some(choice)).len(), 2, "no choice this language has");
    }
}

#[test]
fn without_a_configuration_only_ruff_joins() {
    let root = project(&[("a.py", "")]);
    let of = |file: &str| companions(&root.join(file), &root, &Choices::default());
    assert_eq!(of("a.py"), [Language::Ruff]);
    for file in ["a.ts", "a.css", "a.md", "a.json", "a.toml", "a.sh"] {
        assert_eq!(of(file), [], "{file}");
    }
}

#[test]
fn ruff_stays_as_the_formatter_when_it_does_not_check() {
    let root = project(&[]);
    let file = root.join("a.py");
    let off = choosing(&Language::Python, Some(CheckerChoice::Off), None);
    assert_eq!(companions(&file, &root, &off), [Language::Ruff]);
    let server = choosing(
        &Language::Python,
        Some(CheckerChoice::Off),
        Some(FormatterChoice::Server),
    );
    assert_eq!(companions(&file, &root, &server), []);
}

#[test]
fn oxfmt_joins_only_where_it_formats() {
    let root = project(&[(".oxfmtrc.json", "{}"), ("both/.prettierrc", "{}")]);
    let of = |file: &str, choices: &Choices| companions(&root.join(file), &root, choices);
    let none = Choices::default();
    assert_eq!(of("a.toml", &none), [Language::Oxfmt]);
    assert_eq!(of("both/a.css", &none), [], "Prettier wins");
    let chosen = choosing(&Language::Css, None, Some(FormatterChoice::Oxfmt));
    assert_eq!(of("both/a.css", &chosen), [Language::Oxfmt]);
}

#[test]
fn a_formatter_stored_under_the_highlighters_name_still_counts() {
    let root = project(&[(".prettierrc", "{}")]);
    let choices = Choices {
        formatters: BTreeMap::from([("javascript".to_string(), FormatterChoice::Server)]),
        ..Choices::default()
    };
    let of = |file: &str| choices.formatter(&root.join(file), &root, Some(&Language::TypeScript));
    assert_eq!(of("a.js"), Formatter::Server);
    assert_eq!(of("a.ts"), Formatter::Prettier);
}

#[test]
fn choices_read_and_write_as_stored() {
    let stored = json!({"TypeScript": "oxlint", "Rust": "clippy", "Go": "off", "CSS": "biome"});
    let read: BTreeMap<String, CheckerChoice> = serde_json::from_value(stored.clone()).unwrap();
    assert_eq!(read["Go"], CheckerChoice::Off);
    assert_eq!(read["CSS"], CheckerChoice::Other("biome".into()));
    assert_eq!(serde_json::to_value(&read).unwrap(), stored);
    let php = |word: &str| serde_json::from_value::<PhpServer>(json!(word)).unwrap();
    assert_eq!(php("phpactor"), PhpServer::Phpactor);
    assert_eq!(php("psalm"), PhpServer::Other("psalm".into()));
}

fn config(settings: Value) -> ServerConfig {
    let mut config = ServerConfig::new("x", Path::new("/bin/x"), Path::new("/"), vec![]);
    config.settings = settings;
    config
}

#[test]
fn rust_checks_with_cargo_check_unless_clippy_is_chosen_or_it_is_off() {
    let mut started = config(json!({"rust-analyzer": {"cachePriming": {"enable": false}}}));
    started.set_checker(&Language::Rust, &Choices::default());
    let settings = &started.settings["rust-analyzer"];
    assert_eq!(
        (&settings["check"]["command"], &settings["checkOnSave"]),
        (&json!("check"), &json!(true))
    );
    assert_eq!(settings["cachePriming"]["enable"], false, "what was set stays");
    assert_eq!(started.initialization_options.as_ref().unwrap()["checkOnSave"], true);
    assert_eq!(
        follow_checker(&Language::Rust, &started.settings, &Choices::default()),
        None
    );
    let clippy = choosing(&Language::Rust, Some(CheckerChoice::Clippy), None);
    let Some(Follows::Settings(changed)) = follow_checker(&Language::Rust, &started.settings, &clippy) else {
        panic!("rust-analyzer follows while it runs");
    };
    assert_eq!(changed["rust-analyzer"]["check"]["command"], "clippy");
    let off = choosing(&Language::Rust, Some(CheckerChoice::Off), None);
    started.set_checker(&Language::Rust, &off);
    assert_eq!(started.settings["rust-analyzer"]["checkOnSave"], false);
}

#[test]
fn gopls_shellcheck_and_ruff_follow_their_switch() {
    let mut go = config(json!({"gopls": {}}));
    go.set_checker(&Language::Go, &Choices::default());
    assert_eq!(go.settings["gopls"]["staticcheck"], true);

    let off = choosing(&Language::Shell, Some(CheckerChoice::Off), None);
    let mut shell = config(json!({"bashIde": {"shellcheckPath": "/tools/shellcheck"}}));
    assert_eq!(
        follow_checker(&Language::Shell, &shell.settings, &off),
        Some(Follows::Restart)
    );
    shell.set_checker(&Language::Shell, &off);
    assert_eq!(shell.settings["bashIde"]["shellcheckPath"], "");
    assert_eq!(follow_checker(&Language::Shell, &shell.settings, &off), None);

    let off = choosing(&Language::Python, Some(CheckerChoice::Off), None);
    let mut ruff = config(Value::Null);
    ruff.set_checker(&Language::Ruff, &off);
    let options = ruff.initialization_options.as_ref().unwrap();
    assert_eq!(options["settings"]["lint"]["enable"], false);
    assert_eq!(
        follow_checker(&Language::Ruff, &ruff.settings, &Choices::default()),
        Some(Follows::Restart)
    );
}

#[test]
fn only_intelephense_gets_the_license_key_and_it_is_never_printed() {
    let mut config = ServerConfig::new("intelephense", Path::new("/bin/x"), Path::new("/"), vec![]);
    config.initialization_options = Some(json!({"storagePath": "/cache"}));
    config.set_intelephense_key("SECRET123");
    assert_eq!(
        config.initialization_options.as_ref().unwrap()["licenceKey"],
        "SECRET123"
    );
    assert!(!format!("{config:?}").contains("SECRET123"));
    config.label = "phpactor".into();
    config.initialization_options = Some(json!({}));
    config.set_intelephense_key("SECRET123");
    assert_eq!(config.initialization_options, Some(json!({})));
}

#[test]
fn a_menu_offers_only_what_the_language_has() {
    for language in crate::language::BUILT_IN {
        assert!(!checkers(&language).contains(&CheckerChoice::Other(String::new())));
        let choices = checkers(&language);
        assert!(
            choices.is_empty() || choices.contains(&CheckerChoice::Off),
            "{language:?}"
        );
    }
    assert_eq!(formatters(&Language::Rust), []);
    assert_eq!(checkers(&Language::Java), []);
}
