use std::collections::HashSet;

use serde_json::Value;

use super::*;

fn hex(digest: &str) -> bool {
    digest.len() == 64 && digest.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[test]
fn every_tool_has_a_pin_with_a_folder_of_its_own() {
    let ids: HashSet<&str> = Tool::ALL.iter().map(|tool| tool.pin().id).collect();
    assert_eq!(ids.len(), Tool::ALL.len());
    for tool in Tool::ALL {
        let pin = tool.pin();
        assert_eq!(Tool::by_id(pin.id), Some(tool));
        assert!(!pin.version.is_empty() && !pin.program.is_empty(), "{tool:?}");
        assert!(
            !pin.version.contains(['/', '^', '~', '*', ' ']) && pin.version != "latest",
            "{tool:?}"
        );
        assert!(pin.id.bytes().all(|b| b.is_ascii_lowercase() || b == b'-'), "{tool:?}");
    }
    assert_eq!(Tool::by_id("../bin"), None);
}

#[test]
fn every_archive_has_a_checksum_for_both_processors_and_an_address_that_names_its_version() {
    for tool in Tool::ALL {
        let pin = tool.pin();
        let files: Vec<&File> = match &pin.origin {
            Origin::Archive { .. } => ["aarch64", "x86_64"]
                .iter()
                .map(|arch| pin.origin.file(arch).unwrap_or_else(|| panic!("{tool:?} for {arch}")))
                .collect(),
            Origin::Source(file) => vec![file],
            _ => continue,
        };
        for file in files {
            assert!(file.url.starts_with("https://"), "{tool:?}");
            assert!(
                file.url.replace("%2B", "+").contains(pin.version),
                "{tool:?}: {}",
                file.url
            );
            assert!(hex(file.sha256), "{tool:?}");
        }
        assert!(pin.origin.file("sparc").is_none_or(|file| file.arch.is_none()));
    }
}

/// The packages of npm lock files that want to run a script, none of which the servers need.
const UNUSED_SCRIPTS: &[(&str, &str)] = &[
    ("basedpyright", "node_modules/fsevents"),
    ("intelephense", "node_modules/protobufjs"),
    ("vscode-langservers-extracted", "node_modules/core-js"),
];

#[test]
fn every_npm_lock_fixes_the_pinned_version_and_a_hash_and_the_registry_of_every_package() {
    for tool in Tool::ALL {
        let pin = tool.pin();
        let Origin::Npm {
            package,
            manifest,
            lock,
            ..
        } = &pin.origin
        else {
            continue;
        };
        let manifest: Value = serde_json::from_str(manifest).unwrap();
        let lock: Value = serde_json::from_str(lock).unwrap();
        assert_eq!(manifest["dependencies"][package], pin.version, "{tool:?}");
        assert_eq!(manifest["dependencies"].as_object().unwrap().len(), 1, "{tool:?}");
        assert!(manifest.get("scripts").is_none(), "{tool:?}");
        let packages = lock["packages"].as_object().unwrap();
        assert_eq!(
            packages[&format!("node_modules/{package}")]["version"],
            pin.version,
            "{tool:?}"
        );
        for (name, entry) in packages.iter().filter(|(name, _)| !name.is_empty()) {
            let text = |field: &str| entry[field].as_str().unwrap_or_default();
            assert!(text("integrity").starts_with("sha512-"), "{tool:?}: {name}");
            assert!(
                text("resolved").starts_with("https://registry.npmjs.org/"),
                "{tool:?}: {name}"
            );
            assert!(
                entry["hasInstallScript"] != true || UNUSED_SCRIPTS.contains(&(pin.id, name)),
                "{tool:?}: whether the tool works without the script of {name} is not checked"
            );
        }
    }
}

#[test]
fn the_oxc_tools_lock_their_native_part_for_both_processors() {
    for (tool, scope) in [(Tool::Oxlint, "@oxlint"), (Tool::Oxfmt, "@oxfmt")] {
        let Origin::Npm { lock, .. } = &tool.pin().origin else {
            panic!("{tool:?} comes from npm");
        };
        for arch in ["arm64", "x64"] {
            assert!(
                lock.contains(&format!("node_modules/{scope}/binding-darwin-{arch}")),
                "{tool:?}"
            );
        }
    }
}

#[test]
fn go_gem_and_dotnet_tools_fix_their_dependencies() {
    for tool in Tool::ALL {
        let pin = tool.pin();
        match &pin.origin {
            Origin::Go { module, sums } => {
                assert_eq!((sums[0].0, sums[0].1), (*module, pin.version));
                assert!(sums.iter().all(|(_, _, sum)| sum.starts_with("h1:") && sum.len() == 47));
            }
            Origin::Gems(gems) => {
                let last = gems.last().unwrap();
                assert_eq!((last.name, last.version), (pin.id, pin.version));
                assert!(gems.iter().all(|gem| hex(gem.sha256)));
                assert_eq!(last.url(), format!("https://rubygems.org/downloads/{}", last.file()));
            }
            Origin::Nuget { sha256, .. } => assert!(hex(sha256)),
            _ => continue,
        }
        assert!(
            pin.toolchain.is_some(),
            "{tool:?} is installed with the user's toolchain"
        );
    }
}

#[test]
fn only_intelephense_asks_for_its_license() {
    let asking: Vec<Tool> = Tool::ALL.into_iter().filter(|tool| tool.consent().is_some()).collect();
    assert_eq!(asking, [Tool::Intelephense]);
    assert_eq!(Tool::Intelephense.consent().as_deref(), Some("intelephense@1"));
    let license = Tool::Intelephense.pin().license.unwrap();
    assert!(license.text.contains("By installing this software you agree"));
}

#[test]
fn a_tool_that_needs_another_needs_nothing_further() {
    for tool in Tool::ALL {
        if let Some(needed) = tool.pin().needs {
            assert!(needed.pin().needs.is_none(), "{tool:?}");
        }
    }
    assert_eq!(Tool::Jdtls.pin().needs, Some(Tool::Jdk));
    assert!(Tool::Vtsls.runs_on_node() && Tool::Eslint.runs_on_node() && !Tool::Taplo.runs_on_node());
}
