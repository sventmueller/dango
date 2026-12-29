//! What the bundle holds, says of itself and is signed with.

use ide_product::URL_SCHEME;

use super::*;

const BUILDS: [Build; 4] = [
    Build::Debug,
    Build::Release,
    Build::Selftest {
        release: false,
        dictation: false,
    },
    Build::Selftest {
        release: true,
        dictation: false,
    },
];

const DICTATING_SELFTEST: Build = Build::Selftest {
    release: true,
    dictation: true,
};

#[test]
fn a_missing_signing_certificate_is_made_in_a_private_folder_imported_and_then_used_by_its_hash() {
    use std::os::unix::fs::PermissionsExt;

    use crate::shell::fake::{Fake, arg};

    let mut imported = false;
    let mut folders = Vec::new();
    let mut sh = Fake::new(|cmd: &Command, line: &str| {
        if line.starts_with("security find-identity") {
            let listed = if imported {
                "  1) ABCD \"N Local Signing\"\n     1 identities found\n"
            } else {
                "     0 identities found\n"
            };
            return (0, listed.into());
        }
        if line.starts_with("/usr/bin/openssl req") {
            let folder = arg(cmd, Some("-keyout")).parent().unwrap().to_path_buf();
            let mode = std::fs::metadata(&folder).unwrap().permissions().mode() & 0o777;
            folders.push((folder, mode));
        }
        imported |= line.starts_with("security import");
        (0, String::new())
    });
    assert_eq!(signing_identity_named(&mut sh, "N Local Signing").unwrap(), "ABCD");
    let programs: Vec<String> = sh
        .commands
        .iter()
        .map(|line| line.split(' ').take(2).collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        programs,
        [
            "security find-identity",
            "/usr/bin/openssl req",
            "/usr/bin/openssl pkcs12",
            "security import",
            "security find-identity"
        ]
    );
    assert!(sh.commands[1].contains("-subj /CN=N Local Signing -addext extendedKeyUsage=critical,codeSigning"));
    assert!(sh.commands[3].ends_with("-T /usr/bin/codesign"));
    drop(sh);
    let (folder, mode) = &folders[0];
    assert_eq!(*mode, 0o700);
    assert!(!folder.exists(), "the key leaves no copy behind");

    let mut known = Fake::new(|_: &Command, _: &str| (0, "  1) EF01 \"N Local Signing\"\n".into()));
    assert_eq!(signing_identity_named(&mut known, "N Local Signing").unwrap(), "EF01");
    assert_eq!(known.commands.len(), 1);
    let mut unusable = Fake::new(|_: &Command, _: &str| (0, String::new()));
    let failed = signing_identity_named(&mut unusable, "N Local Signing").unwrap_err();
    assert_eq!(failed, "the new certificate \"N Local Signing\" cannot sign code");
}

fn de_en() -> Vec<String> {
    vec!["de".to_string(), "en".to_string()]
}

fn value_of(plist: &str, key: &str) -> String {
    let after = plist
        .split(&format!("<key>{key}</key>\n"))
        .nth(1)
        .unwrap_or_else(|| panic!("no {key}"));
    after.lines().next().unwrap().trim().to_string()
}

#[test]
fn each_build_has_its_profile_bundle_and_identifier() {
    let seen: Vec<_> = BUILDS
        .iter()
        .map(|b| (b.profile(), b.app_name(), b.bundle_id()))
        .collect();
    assert_eq!(
        seen,
        [
            ("debug", format!("{NAME} Debug.app"), format!("{BUNDLE_ID}.debug")),
            ("release", format!("{NAME}.app"), BUNDLE_ID.to_string()),
            ("debug", format!("{NAME} Selftest.app"), format!("{BUNDLE_ID}.selftest")),
            (
                "release",
                format!("{NAME} Selftest.app"),
                format!("{BUNDLE_ID}.selftest")
            ),
        ]
    );
    for build in BUILDS {
        assert!(build.app().ends_with(Path::new(build.profile()).join(build.app_name())));
        assert!(!build.bundle_id().to_lowercase().contains(&NAME.to_lowercase()));
    }
    assert_eq!(
        executable(&Build::Debug.app()),
        Build::Debug.app().join("Contents/MacOS").join(NAME)
    );
}

#[test]
fn the_distribution_is_the_release_app_with_sparkle_in_a_folder_of_its_own() {
    let distribution = Build::Distribution(Processor::AppleSilicon);
    assert_eq!(distribution.bundle_id(), Build::Release.bundle_id());
    assert_eq!(distribution.app_name(), Build::Release.app_name());
    assert_eq!(distribution.url_scheme(), Build::Release.url_scheme());
    assert!(distribution.release() && distribution.updates() && !Build::Release.updates());
    assert!(
        distribution
            .app()
            .ends_with(Path::new("distribution/arm64").join(distribution.app_name()))
    );
    assert_ne!(distribution.app(), Build::Distribution(Processor::Intel).app());
    assert_ne!(distribution.app(), Build::Release.app());
    let feed = updates::Feed {
        url: "https://h.example/latest/download/appcast.xml",
        key: "a2V5",
    };
    let plist = info_plist(distribution, "1.2.3", &de_en(), Some(&feed));
    assert_eq!(value_of(&plist, "SUFeedURL"), format!("<string>{}</string>", feed.url));
    assert_eq!(value_of(&plist, "SUPublicEDKey"), "<string>a2V5</string>");
    assert!(
        !plist.contains("SUEnableInstallerLauncherService"),
        "only a sandboxed app needs it"
    );
    for build in BUILDS {
        assert!(!info_plist(build, "1.2.3", &de_en(), Some(&feed)).contains("SUFeedURL"));
    }
    assert_eq!(distribution.features(), ["dictation"], "E46: the release dictates");
    assert_eq!(entitlements(distribution), entitlements(Build::Release));
    assert!(
        !entitlements_plist(entitlements(distribution)).contains("app-sandbox"),
        "E2: no App Sandbox"
    );
    assert!(plist.contains("<key>NSMicrophoneUsageDescription</key>"));
}

#[test]
fn a_service_lies_in_the_app_and_carries_its_own_identifier() {
    let service = Service {
        name: "Decoder",
        package: PACKAGE,
        program: "ide-decoder",
        entitlements: &["com.apple.security.app-sandbox"],
    };
    let app = Build::Release.app();
    assert_eq!(
        service.executable(&app),
        app.join("Contents/XPCServices/Decoder.xpc/Contents/MacOS/ide-decoder")
    );
    assert_eq!(service.bundle_id(Build::Debug), format!("{BUNDLE_ID}.debug.decoder"));
    let plist = service.info_plist(Build::Release, "1.2.3");
    assert_eq!(value_of(&plist, "CFBundlePackageType"), "<string>XPC!</string>");
    assert_eq!(value_of(&plist, "CFBundleExecutable"), "<string>ide-decoder</string>");
    assert_eq!(
        value_of(&plist, "CFBundleIdentifier"),
        format!("<string>{BUNDLE_ID}.decoder</string>")
    );
    assert!(entitlements_plist(service.entitlements).contains("app-sandbox"));
    for service in SERVICES {
        assert!(!service.name.contains(' ') && !service.program.is_empty());
        assert!(
            service.entitlements.contains(&"com.apple.security.app-sandbox"),
            "{}",
            service.name
        );
    }
}

#[test]
fn the_render_page_comes_without_the_formula_field() {
    let dir = std::env::temp_dir().join(format!("xtask-render-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (splat, resources) = (dir.join("splat"), dir.join("bundle"));
    for folder in ["js/mathjax", "js/mathlive-fonts"] {
        std::fs::create_dir_all(splat.join(folder)).unwrap();
    }
    std::fs::create_dir_all(&resources).unwrap();
    for file in [
        "render.html",
        "mathfield.html",
        "js/render.js",
        "js/mermaid.min.js",
        "js/LICENSE-mermaid",
        "js/mathjax/tex.js",
        "js/mathlive.min.js",
        "js/mathfield-page.js",
        "js/LICENSE-mathlive",
        "js/mathlive-fonts/a.woff2",
        "js/.DS_Store",
    ] {
        std::fs::write(splat.join(file), file).unwrap();
    }
    let copied = render_page::copy_render_page(&splat, &resources);
    let mut found: Vec<String> = Vec::new();
    let mut pending = vec![resources.clone()];
    while let Some(at) = pending.pop() {
        for entry in std::fs::read_dir(&at).unwrap().flatten() {
            if entry.path().is_dir() {
                pending.push(entry.path());
            } else {
                found.push(entry.path().strip_prefix(&resources).unwrap().display().to_string());
            }
        }
    }
    found.sort();
    let _ = std::fs::remove_dir_all(&dir);
    copied.unwrap();
    assert_eq!(
        found,
        [
            "js/LICENSE-mermaid",
            "js/mathjax/tex.js",
            "js/mermaid.min.js",
            "js/render.js",
            "render.html"
        ]
    );
}

#[test]
fn options_choose_the_build() {
    assert_eq!(Build::of(false, false), Build::Debug);
    assert_eq!(Build::of(true, false), Build::Release);
    assert_eq!(
        Build::of(false, true),
        Build::Selftest {
            release: false,
            dictation: false
        }
    );
    assert_eq!(Build::of(true, true), BUILDS[3]);
}

#[test]
fn dictation_is_in_every_app_build_and_where_a_scenario_asks_for_it() {
    assert_eq!(Build::Debug.features(), ["dictation"]);
    assert_eq!(Build::Release.features(), ["dictation"]);
    assert_eq!(BUILDS[3].features(), ["selftest"]);
    assert_eq!(DICTATING_SELFTEST.features(), ["selftest", "dictation"]);
    for build in BUILDS.into_iter().chain([DICTATING_SELFTEST]) {
        let plist = info_plist(build, "1.2.3", &de_en(), None);
        let entitlements = entitlements_plist(entitlements(build));
        assert_eq!(
            plist.contains("<key>NSMicrophoneUsageDescription</key>"),
            build.dictation(),
            "{build:?}"
        );
        assert_eq!(
            entitlements.contains("com.apple.security.device.audio-input"),
            build.dictation(),
            "{build:?}"
        );
    }
}

#[test]
fn the_property_list_names_the_program_the_build_and_the_version() {
    for build in BUILDS {
        let plist = info_plist(build, "1.2.3", &de_en(), None);
        assert_eq!(
            value_of(&plist, "CFBundleIdentifier"),
            format!("<string>{}</string>", build.bundle_id())
        );
        for key in ["CFBundleExecutable", "CFBundleName", "CFBundleDisplayName"] {
            assert_eq!(value_of(&plist, key), format!("<string>{NAME}</string>"));
        }
        for key in ["CFBundleShortVersionString", "CFBundleVersion"] {
            assert_eq!(value_of(&plist, key), "<string>1.2.3</string>");
        }
        assert_eq!(value_of(&plist, "CFBundleDevelopmentRegion"), "<string>en</string>");
        for key in ["CFBundleIconFile", "CFBundleIconName"] {
            assert_eq!(value_of(&plist, key), "<string>AppIcon</string>");
        }
        assert_eq!(value_of(&plist, "LSMinimumSystemVersion"), "<string>14.0</string>");
        assert_eq!(value_of(&plist, "ITSAppUsesNonExemptEncryption"), "<false/>");
        assert_eq!(value_of(&plist, "NSAllowsArbitraryLoadsInWebContent"), "<true/>");
        assert!(!plist.contains("<key>NSAllowsArbitraryLoads</key>"));
        assert!(plist.contains(
            "<key>CFBundleLocalizations</key>\n\t<array>\n\t\t<string>de</string>\n\t\t<string>en</string>\n\t</array>"
        ));
        assert!(plist.contains("<string>public.folder</string>"));
        assert_eq!(plist.contains("UsageDescription"), build.dictation());
        assert!(
            !plist.contains("<string>Default</string>"),
            "the app never claims a type for good"
        );
    }
}

#[test]
fn only_the_release_answers_the_products_url_scheme_and_the_selftest_none() {
    let schemes = |build| {
        let plist = info_plist(build, "1.2.3", &de_en(), None);
        plist
            .split("<key>CFBundleURLSchemes</key>\n\t\t\t<array>\n")
            .skip(1)
            .map(|rest| rest.lines().next().unwrap().trim().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(schemes(Build::Release), [format!("<string>{URL_SCHEME}</string>")]);
    assert_eq!(schemes(Build::Debug), [format!("<string>{URL_SCHEME}-debug</string>")]);
    assert!(schemes(BUILDS[3]).is_empty());
    assert!(!info_plist(BUILDS[3], "1.2.3", &[], None).contains("CFBundleURLTypes"));
}

#[test]
fn the_localizations_are_the_language_folders_of_the_resources() {
    let dir = std::env::temp_dir().join(format!("xtask-languages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    for folder in ["en.lproj", "de.lproj", "images"] {
        std::fs::create_dir_all(dir.join(folder)).unwrap();
    }
    std::fs::write(dir.join("notes.lproj"), "a file, not a folder").unwrap();
    let found = languages(&dir);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(found.unwrap(), ["de", "en"]);
    assert!(languages(&dir).unwrap().is_empty());
}

#[test]
fn no_build_asks_for_the_app_sandbox() {
    for build in BUILDS {
        let plist = entitlements_plist(entitlements(build));
        assert!(plist.starts_with(PLIST_HEAD) && plist.ends_with("</dict>\n</plist>\n"));
        assert!(!plist.contains("app-sandbox"));
    }
}

#[test]
fn an_entitlement_is_switched_on_by_its_key() {
    let plist = entitlements_plist(&["com.apple.security.device.audio-input"]);
    assert!(plist.contains("<dict>\n\t<key>com.apple.security.device.audio-input</key>\n\t<true/>\n</dict>"));
}

#[test]
fn the_certificate_carries_the_identifier_not_the_display_name() {
    assert_eq!(identity_name(), format!("{BUNDLE_ID} Local Signing"));
    assert!(!identity_name().to_lowercase().contains(&NAME.to_lowercase()));
}

#[test]
fn the_signing_certificate_is_found_by_its_exact_name() {
    let listed = "Policy: Code Signing\n  Matching identities\n  \
                  1) 1111111111111111111111111111111111111111 \"Apple Development: Someone (TEAM)\"\n  \
                  2) 2222222222222222222222222222222222222222 \"local.agentide Local Signing Old\" (CSSMERR_TP_NOT_TRUSTED)\n  \
                  3) 3333333333333333333333333333333333333333 \"local.agentide Local Signing\" (CSSMERR_TP_NOT_TRUSTED)\n  \
                  4) 4444444444444444444444444444444444444444 \"local.agentide Local Signing\" (CSSMERR_TP_NOT_TRUSTED)\n     \
                  4 identities found\n\n  Valid identities only\n  \
                  1) 1111111111111111111111111111111111111111 \"Apple Development: Someone (TEAM)\"\n     \
                  1 valid identities found\n";
    assert_eq!(
        identity_hash(listed, "local.agentide Local Signing"),
        Some("3333333333333333333333333333333333333333")
    );
    assert_eq!(
        identity_hash(listed, "Apple Development: Someone (TEAM)"),
        Some("1111111111111111111111111111111111111111")
    );
    assert_eq!(identity_hash(listed, "local.agentide"), None);
    assert_eq!(
        identity_hash("     0 identities found\n", "local.agentide Local Signing"),
        None
    );
}

#[test]
fn a_program_for_another_processor_or_for_both_stops_the_release() {
    use crate::shell::fake::Fake;

    let app = Path::new("/r/Dango.app");
    let service = SERVICES[0].executable(app);
    for wrong in ["x86_64", "x86_64 arm64"] {
        let mut sh = Fake::new(|_: &Command, line: &str| {
            let archs = if line.ends_with("/MacOS/Dango") { "arm64" } else { wrong };
            (0, format!("{archs}\n"))
        });
        let failed = check_processor(&mut sh, app, Processor::AppleSilicon).unwrap_err();
        assert_eq!(
            failed,
            format!("{} is built for {wrong}, not for arm64 alone", service.display())
        );
        assert_eq!(sh.commands[0], format!("lipo -archs {}", executable(app).display()));
    }
}
