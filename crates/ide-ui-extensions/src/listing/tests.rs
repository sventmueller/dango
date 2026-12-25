use std::collections::BTreeSet;

use ide_extensions::{App, Digest, Error, User};
use ide_theme::Theme;

use super::*;

fn id(text: &str) -> ExtensionId {
    ExtensionId::new(text).unwrap()
}

fn version(text: &str) -> Version {
    Version::new(text).unwrap()
}

fn entry(name: &str, newest: &str, provides: &[Kind]) -> Entry {
    Entry {
        id: id(name),
        name: name.to_uppercase(),
        version: version(newest),
        description: String::new(),
        authors: vec!["Ada".into()],
        repository: None,
        schema: 1,
        interface: None,
        provides: provides.iter().copied().collect(),
        provides_more: false,
        published_at: String::new(),
        downloads: 1200,
    }
}

fn package(name: &str, own: &str, used: Use, themes: &[(&str, bool)]) -> Stocked {
    Stocked {
        installed: Installed {
            key: Key {
                id: id(name),
                version: version(own),
                sha256: Digest::new(&"a".repeat(64)).unwrap(),
            },
            name: name.to_uppercase(),
            origin: Origin::Gallery,
            installed_at: 0,
            archive_sha256: None,
            used,
            others: vec![User {
                app: App {
                    id: "other".into(),
                    name: "Andere".into(),
                },
                key: Key {
                    id: id(name),
                    version: version(own),
                    sha256: Digest::new(&"a".repeat(64)).unwrap(),
                },
                enabled: true,
                running: false,
            }],
        },
        contents: BTreeSet::from([Kind::Themes, Kind::ContextServers]),
        themes: themes.iter().map(|(name, dark)| Theme::new(*name, *dark)).collect(),
        icon_sets: Vec::new(),
        description: "Leise Farben".into(),
        authors: Vec::new(),
        repository: Some("https://example.org/dusk".into()),
        license: License::Unknown,
        carries_code: false,
    }
}

fn stock(versions: Vec<Stocked>) -> Stock {
    Stock {
        versions,
        ..Stock::default()
    }
}

fn action(entry: &Entry, stock: &Stock, working: &Working) -> Action {
    offered(std::slice::from_ref(entry), stock, working, &|n| n.to_string())
        .remove(0)
        .action
}

#[test]
fn a_button_follows_what_is_installed() {
    let entry = entry("dusk", "1.2.0", &[Kind::Themes]);
    let none = Working::new();
    assert_eq!(
        action(&entry, &Stock::default(), &none),
        Action::Install(version("1.2.0"))
    );
    let older = stock(vec![package("dusk", "1.0.0", Use::On, &[("Dusk", true)])]);
    assert_eq!(action(&entry, &older, &none), Action::Update(version("1.2.0")));
    let now = stock(vec![package("dusk", "1.2.0", Use::On, &[("Dusk", true)])]);
    assert!(matches!(action(&entry, &now, &none), Action::Use(_)));
    let off = stock(vec![package("dusk", "1.2.0", Use::Off, &[])]);
    assert_eq!(action(&entry, &off, &none), Action::Off);
    let theirs = stock(vec![package("dusk", "1.2.0", Use::No, &[])]);
    assert!(matches!(action(&entry, &theirs, &none), Action::Adopt(_)));
    let theirs_older = stock(vec![package("dusk", "1.0.0", Use::No, &[])]);
    assert_eq!(action(&entry, &theirs_older, &none), Action::Install(version("1.2.0")));
    let working = Working::from([(id("dusk"), Some(40))]);
    assert_eq!(action(&entry, &now, &working), Action::Working(Some(40)));
}

#[test]
fn a_line_of_what_is_installed_says_whether_it_is_on() {
    let none = Working::new();
    for (used, expected) in [(Use::On, Some(true)), (Use::Off, Some(false)), (Use::No, None)] {
        let stock = stock(vec![package("dusk", "1.2.0", used, &[])]);
        let lines = installed(&stock, &[], &none, &Query::default());
        assert_eq!(lines.first().and_then(|line| line.enabled), expected);
    }
    let broken = Stock {
        broken: vec![(package("dusk", "1.2.0", Use::Off, &[]).installed, Error::Cancelled)],
        ..Stock::default()
    };
    let lines = installed(&broken, &[], &none, &Query::default());
    assert_eq!((&lines[0].action, lines[0].enabled), (&Action::Broken, Some(false)));
}

#[test]
fn a_package_for_another_app_version_says_which_way() {
    let mut later = entry("dusk", "2.0.0", &[]);
    later.schema = 9;
    assert_eq!(action(&later, &Stock::default(), &Working::new()), Action::TooNew);
}

#[test]
fn an_offered_line_names_what_the_app_uses_of_it() {
    let entry = entry("dusk", "1.2.0", &[Kind::Themes, Kind::ContextServers]);
    let lines = offered(&[entry], &Stock::default(), &Working::new(), &|n| n.to_string());
    assert_eq!(lines[0].detail, "Themes · 1200 Downloads");
}

#[test]
fn installed_lines_leave_out_what_only_another_app_has_and_name_the_news() {
    let stock = stock(vec![
        package("ash", "1.0.0", Use::No, &[]),
        package("dusk", "1.0.0", Use::No, &[]),
        package("dusk", "1.1.0", Use::On, &[]),
        package("moss", "1.0.0", Use::On, &[]),
    ]);
    let update = Update {
        id: id("dusk"),
        installed: version("1.1.0"),
        entry: Some(entry("dusk", "1.2.0", &[])),
        needs_app: None,
    };
    let lines = installed(&stock, &[update], &Working::new(), &Query::default());
    let names: Vec<&str> = lines.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(names, ["DUSK", "MOSS"]);
    assert_eq!(lines[0].action, Action::Update(version("1.2.0")));
    assert!(
        lines[0].detail.ends_with("Version 1.2.0 verfügbar"),
        "{}",
        lines[0].detail
    );
    assert!(lines[1].detail.ends_with("auch in Andere"), "{}", lines[1].detail);
    let query = Query {
        words: "mos".into(),
        kind: None,
    };
    assert_eq!(installed(&stock, &[], &Working::new(), &query).len(), 1);
    let query = Query {
        words: String::new(),
        kind: Some(Kind::Snippets),
    };
    assert!(installed(&stock, &[], &Working::new(), &query).is_empty());
}

#[test]
fn what_only_another_app_has_is_offered_though_the_gallery_does_not_list_it() {
    let stock = stock(vec![
        package("ash", "1.0.0", Use::No, &[]),
        package("birch", "1.0.0", Use::No, &[]),
        package("dusk", "1.0.0", Use::No, &[]),
        package("dusk", "1.1.0", Use::On, &[]),
        Stocked {
            contents: BTreeSet::from([Kind::ContextServers]),
            ..package("moss", "1.0.0", Use::No, &[])
        },
    ]);
    let listed = [entry("birch", "1.0.0", &[Kind::Themes])];
    let lines = shared(&listed, &stock, &Working::new(), &Query::default());
    let names: Vec<&str> = lines.iter().map(|line| line.title.as_str()).collect();
    assert_eq!(names, ["ASH"]);
    assert!(matches!(lines[0].action, Action::Adopt(_)) && lines[0].enabled.is_none());
    let query = Query {
        words: "dus".into(),
        kind: None,
    };
    assert!(shared(&listed, &stock, &Working::new(), &query).is_empty());
}

#[test]
fn installed_lines_leave_out_what_this_app_cannot_use() {
    let holding = |name: &str, kinds: &[Kind]| Stocked {
        contents: kinds.iter().copied().collect(),
        ..package(name, "1.0.0", Use::On, &[])
    };
    let stock = stock(vec![
        holding("birch", &[Kind::Languages, Kind::Grammars, Kind::LanguageServers]),
        holding("dusk", &[Kind::Themes, Kind::LanguageServers]),
        holding("fern", &[Kind::Snippets]),
        holding("moss", &[Kind::ContextServers]),
    ]);
    let lines = installed(&stock, &[], &Working::new(), &Query::default());
    let names: Vec<&str> = lines.iter().map(|line| line.title.as_str()).collect();
    if cfg!(feature = "languages") {
        assert_eq!(names, ["BIRCH", "DUSK", "FERN"]);
    } else {
        assert_eq!(names, ["DUSK"]);
    }
}

#[test]
fn the_detail_names_licence_contents_and_what_is_not_used() {
    let stock = stock(vec![package(
        "dusk",
        "1.0.0",
        Use::On,
        &[("Dusk", true), ("Dawn", false)],
    )]);
    let detail = detail(&id("dusk"), None, &stock).unwrap();
    assert_eq!(detail.enabled, Some(true));
    assert_eq!(
        detail.text,
        [
            "Leise Farben",
            "Autor unbekannt · Lizenz unbekannt",
            "Version 1.0.0 · Aus der Galerie",
            "Enthält: Dusk, Dawn",
            "Wird nicht verwendet: MCP-Server",
        ]
    );
    assert_eq!(super::detail(&id("gone"), None, &stock), None);
}

#[test]
fn a_package_is_used_first_in_the_theme_that_fits_the_windows() {
    let both = package("dusk", "1.0.0", Use::On, &[("Dusk", true), ("Dawn", false)]);
    assert_eq!(first_theme(&both, false), Some("Dawn"));
    let dark = package("dusk", "1.0.0", Use::On, &[("Dusk", true)]);
    assert_eq!(first_theme(&dark, false), Some("Dusk"));
    let variants = [("Dawn - No Italics", false), ("Dusk", true), ("Dawn", false)];
    assert_eq!(
        first_theme(&package("dusk", "1.0.0", Use::On, &variants), false),
        Some("Dawn")
    );
}

#[test]
fn a_line_says_why_the_code_of_its_extension_cannot_be_used() {
    let stock = Stock {
        versions: vec![package("birch", "1.0.0", Use::On, &[])],
        ..Stock::default()
    };
    let line = installed(&stock, &[], &Working::new(), &Query::default()).remove(0);
    assert_eq!(line.clone().troubled(None), line);
    let troubled = line.troubled(Some("too new".into()));
    assert!(troubled.failed);
    assert_eq!(troubled.detail, "too new");
}
