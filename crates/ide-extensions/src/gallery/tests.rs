use super::*;
use crate::testing::Canned;
use ide_core::testing::{Scratch, scratch};
use serde_json::json;

/// An entry in the shape the service answers with.
fn entry(id: &str, version: &str, interface: Option<&str>, provides: &[&str]) -> Value {
    json!({
        "id": id, "name": id.to_uppercase(), "version": version, "description": "A\nword",
        "authors": ["Ada Example <ada@example.com>"], "repository": "https://example.com/x",
        "schema_version": 1, "wasm_api_version": interface, "provides": provides,
        "published_at": "2026-09-18T22:55:39Z", "download_count": 12,
    })
}

fn answer(entries: &[Value]) -> Vec<u8> {
    serde_json::to_vec(&json!({ "data": entries })).unwrap()
}

fn gallery() -> (Scratch, Canned, Gallery) {
    let cache = scratch("extensions-gallery");
    let net = Canned::default();
    let gallery = Gallery::new(Arc::new(net.clone()), cache.join("answers"));
    (cache, net, gallery)
}

fn ids(listing: &Listing) -> Vec<&str> {
    listing.entries.iter().map(|entry| entry.id.as_str()).collect()
}

#[test]
fn a_search_asks_the_service_with_words_and_kind_alone() {
    let (_cache, net, gallery) = gallery();
    let address = format!("{API}?max_schema_version=1&filter=quiet%20d%C3%BCsk%26&provides=icon-themes");
    net.answer(&address, &answer(&[entry("dusk", "1.0.0", None, &["icon-themes"])]));
    let listing = gallery.search("  quiet düsk& ", Some(Kind::IconThemes)).unwrap();
    assert_eq!(net.asked(), [address]);
    let found = &listing.entries[0];
    assert_eq!(
        (found.name.as_str(), found.description.as_str(), found.downloads),
        ("DUSK", "A word", 12)
    );
    assert_eq!(found.authors, ["Ada Example"]);
    assert!(listing.outdated.is_none() && !listing.is_cut && listing.as_of > 0);
}

#[test]
fn without_a_network_the_last_answer_is_shown_with_its_time() {
    let (_cache, net, gallery) = gallery();
    let address = format!("{API}?max_schema_version=1");
    net.answer(&address, &answer(&[entry("dusk", "1.0.0", None, &["themes"])]));
    let fresh = gallery.list(None).unwrap();
    net.go_offline();
    let kept = gallery.list(None).unwrap();
    assert_eq!((kept.as_of, &kept.entries), (fresh.as_of, &fresh.entries));
    assert!(kept.outdated.is_some());
    assert_eq!(gallery.kept("", None).unwrap(), Some(fresh));
    assert!(matches!(gallery.search("other", None), Err(Error::Network(_))));
    assert_eq!(gallery.kept("other", None).unwrap(), None);
}

#[test]
fn an_answer_of_another_shape_is_an_error_and_a_broken_entry_costs_only_itself() {
    let (_cache, net, gallery) = gallery();
    let address = format!("{API}?max_schema_version=1");
    net.answer(&address, b"<html>");
    assert!(gallery.list(None).is_err());
    let broken = json!({ "id": "../x", "version": "1.0.0" });
    net.answer(
        &address,
        &answer(&[broken, entry("dusk", "1.0.0", None, &["themes", "holograms"])]),
    );
    let listing = gallery.list(None).unwrap();
    assert_eq!(ids(&listing), ["dusk"]);
    assert!(listing.entries[0].provides_more);
}

#[test]
fn only_what_the_app_can_use_is_offered() {
    let (_cache, net, gallery) = gallery();
    let entries = [
        entry("dusk", "1.0.0", None, &["themes"]),
        entry("birch", "1.0.0", Some("0.7.0"), &["languages", "grammars"]),
        entry("words", "1.0.0", None, &["snippets"]),
        entry("mixed", "1.0.0", None, &["snippets", "icon-themes"]),
        entry("server", "1.0.0", Some("0.7.0"), &["context-servers"]),
        entry("older", "1.0.0", None, &[]),
        entry("older-code", "1.0.0", Some("0.1.0"), &[]),
    ];
    net.answer(&format!("{API}?max_schema_version=1"), &answer(&entries));
    let listing = gallery.list(None).unwrap();
    if cfg!(feature = "languages") {
        assert_eq!(
            ids(&listing),
            ["dusk", "birch", "words", "mixed", "older", "older-code"]
        );
    } else {
        assert_eq!(ids(&listing), ["dusk", "mixed", "older"]);
    }
}

#[test]
fn a_full_answer_says_that_it_is_cut() {
    let (_cache, net, gallery) = gallery();
    let entries: Vec<Value> = (0..LONGEST_LIST)
        .map(|n| entry(&format!("dusk-{n}"), "1.0.0", None, &["themes"]))
        .collect();
    net.answer(&format!("{API}?max_schema_version=1"), &answer(&entries));
    assert!(gallery.list(None).unwrap().is_cut);
}

#[test]
fn an_update_is_the_newest_version_the_app_can_use() {
    let (_cache, net, gallery) = gallery();
    let address = |interface: &str, ids: &str| {
        format!(
            "{API}/updates?min_schema_version=0&max_schema_version=1&min_wasm_api_version=0.0.0\
             &max_wasm_api_version={interface}&ids={ids}"
        )
    };
    net.answer(
        &address(ANY_INTERFACE, "dusk,same,birch,oak,local"),
        &answer(&[
            entry("dusk", "1.10.0", None, &["themes"]),
            entry("same", "1.0.0", None, &["themes"]),
            entry("birch", "3.0.0", Some("0.9.0"), &["languages"]),
            entry("oak", "3.0.0", Some("0.9.0"), &["languages"]),
        ]),
    );
    net.answer(
        &address("0.7.0", "birch,oak"),
        &answer(&[
            entry("birch", "2.0.0", Some("0.7.0"), &["languages"]),
            entry("oak", "1.0.0", Some("0.7.0"), &["languages"]),
        ]),
    );
    let installed = [
        ("dusk", "1.9.0"),
        ("same", "1.0.0"),
        ("birch", "1.0.0"),
        ("oak", "1.0.0"),
        ("local", "1.0.0"),
    ]
    .map(|(id, version)| (ExtensionId::new(id).unwrap(), Version::new(version).unwrap()));
    let updates = gallery.updates(&installed).unwrap();
    let seen: Vec<_> = updates
        .iter()
        .map(|update| {
            let entry = update.entry.as_ref().map(|entry| entry.version.as_str());
            (
                update.id.as_str(),
                entry,
                update.needs_app.as_ref().map(Version::as_str),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("dusk", Some("1.10.0"), None),
            ("birch", Some("2.0.0"), Some("3.0.0")),
            ("oak", None, Some("3.0.0")),
        ]
    );
    assert!(gallery.updates(&[]).unwrap().is_empty());
}

#[test]
fn the_answers_kept_are_bounded() {
    let (cache, net, gallery) = gallery();
    for n in 0..60 {
        net.answer(&format!("{API}?max_schema_version=1&filter=w{n}"), &answer(&[]));
        gallery.search(&format!("w{n}"), None).unwrap();
    }
    assert_eq!(std::fs::read_dir(cache.join("answers")).unwrap().count(), 50);
}

#[test]
fn a_package_is_downloaded_by_id_and_version() {
    let address = download_address(&ExtensionId::new("dusk").unwrap(), &Version::new("1.0.0+a").unwrap());
    assert_eq!(address, format!("{API}/dusk/1.0.0%2Ba/download"));
}
