//! The app bundle: its property list, its XPC services, Sparkle for the distribution, its entitlements and its
//! signature.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::{BUNDLE_ID, NAME};

use crate::*;

pub(crate) mod server_app;

const PLIST_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
"#;

/// A helper program the app starts as an XPC service, from `Contents/XPCServices/<name>.xpc`.
pub(crate) struct Service {
    /// The bundle's name, which the app looks the service up by.
    pub(crate) name: &'static str,
    /// The package whose program the service runs. One other than the app's is built by itself, so that the features
    /// of its dependencies never reach the app.
    pub(crate) package: &'static str,
    pub(crate) program: &'static str,
    /// The entitlements it is signed with, each set to true.
    pub(crate) entitlements: &'static [&'static str],
}

/// The app's XPC services, signed before the app. A service that reads untrusted data, such as a decoder, runs in
/// the App Sandbox, which the app itself never does: `entitlements: &["com.apple.security.app-sandbox"]`.
pub(crate) const SERVICES: &[Service] = &[
    Service {
        // Decodes the pictures of the previews (docs/splat-render.md); the app finds it as its identifier with
        // `.decoder`.
        name: "Decoder",
        package: PACKAGE,
        program: "ide-decoder",
        entitlements: &["com.apple.security.app-sandbox"],
    },
    Service {
        // Runs extensions and their grammars; the app finds it as its identifier with `.extensions`.
        name: "Extensions",
        package: EXTENSION_SERVICE,
        program: EXTENSION_SERVICE,
        entitlements: &[
            "com.apple.security.app-sandbox",
            // Wasmtime maps the machine code it compiles without MAP_JIT, for which `allow-jit` is not enough.
            "com.apple.security.cs.allow-unsigned-executable-memory",
        ],
    },
];

/// The program agents start to reach the app's tools, both the package and the program's name.
pub(crate) const TOOL_SERVER: &str = "ide-mcp";

/// Where the bundle keeps it; the app copies it to its data folder, whose path lasts across updates.
pub(crate) fn tool_server(app: &Path) -> PathBuf {
    app.join("Contents/Helpers").join(TOOL_SERVER)
}

impl Service {
    pub(crate) fn bundle(&self, app: &Path) -> PathBuf {
        app.join("Contents/XPCServices").join(format!("{}.xpc", self.name))
    }

    pub(crate) fn executable(&self, app: &Path) -> PathBuf {
        self.bundle(app).join("Contents/MacOS").join(self.program)
    }

    /// The app's identifier with the service's name, in the build's variant.
    pub(crate) fn bundle_id(&self, build: Build) -> String {
        format!("{}.{}", build.bundle_id(), self.name.to_lowercase())
    }

    pub(crate) fn info_plist(&self, build: Build, version: &str) -> String {
        let (name, program, bundle_id) = (self.name, self.program, self.bundle_id(build));
        format!(
            r#"{PLIST_HEAD}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleExecutable</key>
	<string>{program}</string>
	<key>CFBundleIdentifier</key>
	<string>{bundle_id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{name}</string>
	<key>CFBundlePackageType</key>
	<string>XPC!</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MINIMUM_SYSTEM}</string>
	<key>XPCService</key>
	<dict>
		<key>ServiceType</key>
		<string>Application</string>
	</dict>
</dict>
</plist>
"#
        )
    }
}

/// The program inside a bundle.
pub(crate) fn executable(app: &Path) -> PathBuf {
    app.join("Contents/MacOS").join(NAME)
}

/// The entitlements a build is signed with, each set to true. Never the App Sandbox: the terminal, agents, git and
/// language servers run as child processes, which would inherit it.
pub(crate) fn entitlements(build: Build) -> &'static [&'static str] {
    // The hardened runtime keeps the microphone closed without audio input, and a profiler out of a self-test without
    // get-task-allow.
    match (build, build.dictation()) {
        (Build::Selftest { .. }, true) => &[
            "com.apple.security.device.audio-input",
            "com.apple.security.get-task-allow",
        ],
        (Build::Selftest { .. }, false) => &["com.apple.security.get-task-allow"],
        (_, true) => &["com.apple.security.device.audio-input"],
        (_, false) => &[],
    }
}

pub(crate) fn entitlements_plist(keys: &[&str]) -> String {
    let keys: String = keys
        .iter()
        .map(|key| format!("\t<key>{key}</key>\n\t<true/>\n"))
        .collect();
    format!("{PLIST_HEAD}<dict>\n{keys}</dict>\n</plist>\n")
}

/// Folders and text files the app can open, from the Finder, the Dock and the `open` command. The rank `None` keeps it
/// from becoming the default app for any of them.
const DOCUMENT_TYPES: &str = "\t<key>CFBundleDocumentTypes</key>\n\t<array>\n\t\t<dict>\n\
\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>Folder</string>\n\
\t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>Editor</string>\n\
\t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>None</string>\n\
\t\t\t<key>LSItemContentTypes</key>\n\t\t\t<array>\n\t\t\t\t<string>public.folder</string>\n\t\t\t</array>\n\
\t\t</dict>\n\t\t<dict>\n\
\t\t\t<key>CFBundleTypeName</key>\n\t\t\t<string>Text</string>\n\
\t\t\t<key>CFBundleTypeRole</key>\n\t\t\t<string>Editor</string>\n\
\t\t\t<key>LSHandlerRank</key>\n\t\t\t<string>None</string>\n\
\t\t\t<key>LSItemContentTypes</key>\n\t\t\t<array>\n\t\t\t\t<string>public.text</string>\n\
\t\t\t\t<string>public.source-code</string>\n\t\t\t\t<string>public.data</string>\n\t\t\t</array>\n\
\t\t</dict>\n\t</array>\n";

/// App Transport Security applies to web views too and would refuse every plain-HTTP site in the browser tab; this
/// lifts it for web views only, so the app's own connections keep it.
/// Why the app asks for the microphone, shown in macOS's question; translated with the other texts in the release.
const MICROPHONE_USE: &str = "Dictation turns what you say into text in the editor and in the composer of AI tabs.";

const WEB_CONTENT_TRANSPORT: &str = "\t<key>NSAppTransportSecurity</key>\n\t<dict>\n\
\t\t<key>NSAllowsArbitraryLoadsInWebContent</key>\n\t\t<true/>\n\t</dict>\n";

/// The property list of the app; `feed` is what the distribution's Sparkle reads.
pub(crate) fn info_plist(build: Build, version: &str, languages: &[String], feed: Option<&updates::Feed>) -> String {
    let bundle_id = build.bundle_id();
    let updates = feed.filter(|_| build.updates()).map_or_else(String::new, |feed| {
        format!(
            "\t<key>SUFeedURL</key>\n\t<string>{}</string>\n\t<key>SUPublicEDKey</key>\n\t<string>{}</string>\n",
            feed.url, feed.key
        )
    });
    let localizations: String = languages
        .iter()
        .map(|language| format!("\t\t<string>{language}</string>\n"))
        .collect();
    let microphone = if build.dictation() {
        format!("\t<key>NSMicrophoneUsageDescription</key>\n\t<string>{MICROPHONE_USE}</string>\n")
    } else {
        String::new()
    };
    let url_types = build.url_scheme().map_or_else(String::new, |scheme| {
        format!(
            "\t<key>CFBundleURLTypes</key>\n\t<array>\n\t\t<dict>\n\t\t\t<key>CFBundleURLName</key>\n\
             \t\t\t<string>{bundle_id}</string>\n\t\t\t<key>CFBundleURLSchemes</key>\n\t\t\t<array>\n\
             \t\t\t\t<string>{scheme}</string>\n\t\t\t</array>\n\t\t</dict>\n\t</array>\n"
        )
    });
    format!(
        r#"{PLIST_HEAD}<dict>
	<key>CFBundleDevelopmentRegion</key>
	<string>en</string>
	<key>CFBundleLocalizations</key>
	<array>
{localizations}	</array>
	<key>CFBundleExecutable</key>
	<string>{NAME}</string>
	<key>CFBundleIdentifier</key>
	<string>{bundle_id}</string>
	<key>CFBundleInfoDictionaryVersion</key>
	<string>6.0</string>
	<key>CFBundleName</key>
	<string>{NAME}</string>
	<key>CFBundleDisplayName</key>
	<string>{NAME}</string>
	<key>CFBundlePackageType</key>
	<string>APPL</string>
	<key>CFBundleShortVersionString</key>
	<string>{version}</string>
	<key>CFBundleVersion</key>
	<string>{version}</string>
	<key>CFBundleIconFile</key>
	<string>{ICON_NAME}</string>
	<key>CFBundleIconName</key>
	<string>{ICON_NAME}</string>
	<key>LSApplicationCategoryType</key>
	<string>public.app-category.developer-tools</string>
	<key>LSMinimumSystemVersion</key>
	<string>{MINIMUM_SYSTEM}</string>
	<key>NSHighResolutionCapable</key>
	<true/>
	<key>NSPrincipalClass</key>
	<string>NSApplication</string>
	<key>NSHumanReadableCopyright</key>
	<string>© 2026 Sven Müller</string>
	<key>ITSAppUsesNonExemptEncryption</key>
	<false/>
{WEB_CONTENT_TRANSPORT}{DOCUMENT_TYPES}{url_types}{microphone}{updates}</dict>
</plist>
"#
    )
}

/// The localizations a bundle declares: one per `<language>.lproj` in `resources`, sorted.
pub(crate) fn languages(resources: &Path) -> Result<Vec<String>, String> {
    if !resources.exists() {
        return Ok(Vec::new());
    }
    let mut languages: Vec<String> = files::read_dir(resources)?
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().to_str()?.strip_suffix(".lproj").map(str::to_string))
        .collect();
    languages.sort();
    Ok(languages)
}

/// Copies a folder, without the hidden files the Finder leaves in it.
/// Builds and signs a bundle for this Mac without changing the version.
pub(crate) fn bundle(build: Build) -> Result<PathBuf, String> {
    let version = version()?;
    let app = assemble(build, &version)?;
    sign(&mut System, &app, &signing_identity()?, build, false, None)?;
    register(&app)?;
    Ok(app)
}

/// Builds the debug bundle signed for iCloud.
pub(crate) fn bundle_with_icloud(production: bool) -> Result<PathBuf, String> {
    let build = Build::Debug;
    let app = assemble(build, &version()?)?;
    let identity = icloud::development_identity(&mut System)?;
    sign(
        &mut System,
        &app,
        &identity,
        build,
        false,
        Some(&icloud::Grant::debug(production)),
    )?;
    register(&app)?;
    Ok(app)
}

/// Registers the bundle with Launch Services anew. A bundle rebuilt at the same path otherwise keeps the record of an
/// earlier build, and the About panel then shows the generic app icon instead of the app's own.
pub(crate) fn register(app: &Path) -> Result<(), String> {
    run(Command::new(LSREGISTER).arg("-f").arg(app))
}

/// Launch Services' registration tool, which is not on the PATH.
const LSREGISTER: &str =
    "/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister";

/// Builds the programs for this Mac and lays out the bundle around them, unsigned.
fn assemble(build: Build, version: &str) -> Result<PathBuf, String> {
    let (programs, servers) = linux_server::beside(build, || programs(build))?;
    lay_out(build, version, None, &programs, &servers)
}

/// Builds the distribution for each processor and lays out its bundles, unsigned: each with the programs for its
/// processor alone, the Linux servers for both, Sparkle reading `feed` and the license texts of everything in it.
pub(crate) fn assemble_distribution(version: &str, feed: &updates::Feed) -> Result<Vec<(Processor, PathBuf)>, String> {
    let names = program_names();
    // The features and the Linux servers are the same for either processor.
    let build = Build::Distribution(Processor::AppleSilicon);
    let ((), servers) = linux_server::beside(build, || {
        by_package(&build.features(), |package, names, features| {
            build_mac_programs(&mut System, package, names, features)
        })
    })?;
    Processor::ALL
        .into_iter()
        .map(|processor| {
            let programs: Vec<PathBuf> = names.iter().map(|name| mac_program(processor, name)).collect();
            let app = lay_out(Build::Distribution(processor), version, Some(feed), &programs, &servers)?;
            Ok((processor, app))
        })
        .collect()
}

/// Lays out the bundle around `programs`, in the order of `program_names`, and the Linux `servers`.
fn lay_out(
    build: Build,
    version: &str,
    feed: Option<&updates::Feed>,
    programs: &[PathBuf],
    servers: &linux_server::Servers,
) -> Result<PathBuf, String> {
    let root = root();
    let app = build.app();
    if app.exists() {
        files::remove_dir_all(&app)?;
    }
    let contents = app.join("Contents");
    let resources = contents.join("Resources");
    files::create_dir_all(contents.join("MacOS"))?;
    files::create_dir_all(&resources)?;
    files::copy(&programs[0], executable(&app))?;
    server_app::assemble(&app, build, version, programs.last().ok_or("no server program")?)?;
    for (service, program) in SERVICES.iter().zip(&programs[1..]) {
        files::create_dir_all(service.executable(&app).parent().ok_or("no MacOS folder")?)?;
        files::copy(program, service.executable(&app))?;
        let plist = service.bundle(&app).join("Contents/Info.plist");
        files::write(&plist, service.info_plist(build, version))?;
        run(Command::new("plutil").args(["-lint", "-s"]).arg(&plist))?;
    }
    let helper = tool_server(&app);
    files::create_dir_all(helper.parent().ok_or("no Helpers folder")?)?;
    files::copy(&programs[1 + SERVICES.len()], &helper)?;
    let source = root.join("resources");
    if source.exists() {
        files::copy_dir(&source, &resources)?;
    }
    render_page::copy_render_page(&root.join("../splat/resources"), &resources)?;
    linux_server::carry(servers, &resources)?;
    copy_icon(&resources)?;
    let plist = contents.join("Info.plist");
    files::write(&plist, info_plist(build, version, &languages(&source)?, feed))?;
    run(Command::new("plutil").args(["-lint", "-s"]).arg(&plist))?;
    files::write(contents.join("PkgInfo"), "APPL????")?;
    if let Build::Distribution(processor) = build {
        let sparkle = updates::sparkle(&mut System)?;
        updates::embed_sparkle(&mut System, &app, &sparkle, processor)?;
        files::write(
            resources.join(ACKNOWLEDGEMENTS),
            acknowledgements(&build.features(), Some(&sparkle))?,
        )?;
    }
    Ok(app)
}

/// The programs a bundle carries: the app's, its services', the tool server and last the server app's.
pub(crate) fn program_names() -> Vec<&'static str> {
    packaged().map(|(_, name)| name).collect()
}

/// The programs of `program_names`, each after the package it is built from.
fn packaged() -> impl Iterator<Item = (&'static str, &'static str)> {
    std::iter::once((PACKAGE, PROGRAM))
        .chain(SERVICES.iter().map(|service| (service.package, service.program)))
        .chain([(TOOL_SERVER, TOOL_SERVER), (PACKAGE, server_app::PROGRAM)])
}

/// Has `build` build the programs of each package with its features, in a cargo run of its own, since cargo joins the
/// features of the packages it builds together.
fn by_package(
    app_features: &[&str],
    mut build: impl FnMut(&str, &[&str], &[&str]) -> Result<(), String>,
) -> Result<(), String> {
    let mut packages: Vec<&str> = Vec::new();
    for (package, _) in packaged() {
        if !packages.contains(&package) {
            packages.push(package);
        }
    }
    for package in packages {
        let names: Vec<&str> = packaged()
            .filter(|(of, _)| *of == package)
            .map(|(_, name)| name)
            .collect();
        build(package, &names, if package == PACKAGE { app_features } else { &[] })?;
    }
    Ok(())
}

/// The programs of `program_names`, built for this Mac.
fn programs(build: Build) -> Result<Vec<PathBuf>, String> {
    by_package(&build.features(), |package, names, features| {
        build_for_this_mac(build, package, names, features)
    })?;
    Ok(program_names()
        .iter()
        .map(|name| target_dir().join(build.profile()).join(name))
        .collect())
}

fn build_for_this_mac(build: Build, package: &str, names: &[&str], features: &[&str]) -> Result<(), String> {
    let mut cargo = Command::new(env!("CARGO"));
    cargo.current_dir(root()).args(["build", "--package", package]);
    for name in names {
        cargo.args(["--bin", name]);
    }
    if build.release() {
        cargo.arg("--release");
    }
    if !features.is_empty() {
        cargo.args(["--features", &features.join(",")]);
    }
    run(&mut cargo)
}

/// Signs with the hardened runtime, inside out as Sparkle's documentation prescribes instead of `--deep`: the services,
/// Sparkle's helpers and the server app with their own entitlements first, the app with the build's last; then has
/// codesign check the result. Notarization needs the secure timestamp, a request to Apple that local builds skip;
/// `cloud` embeds the profiles that let the app and its server app use iCloud.
pub(crate) fn sign(
    sh: &mut dyn Shell,
    app: &Path,
    identity: &str,
    build: Build,
    timestamp: bool,
    cloud: Option<&icloud::Grant>,
) -> Result<(), String> {
    let own = match cloud {
        Some(grant) => grant.embed(app, entitlements(build), &build.bundle_id())?,
        None => entitlements_plist(entitlements(build)),
    };
    let plist = |keys: &[&str]| (!keys.is_empty()).then(|| entitlements_plist(keys));
    let mut parts: Vec<(PathBuf, Option<String>)> = SERVICES
        .iter()
        .map(|service| (service.bundle(app), plist(service.entitlements)))
        .collect();
    parts.push((tool_server(app), None));
    if updates::framework(app).exists() {
        let code = updates::framework(app).join("Versions/B");
        parts.extend([
            (code.join("Autoupdate"), None),
            (code.join("Updater.app"), None),
            (updates::framework(app), None),
        ]);
    }
    let server = server_app::bundle(app, build);
    parts.push((server.clone(), Some(server_app::entitlements(&server, build, cloud)?)));
    parts.push((app.to_path_buf(), Some(own)));
    for (index, (part, plist)) in parts.iter().enumerate() {
        // Beside the app, since a release signs the apps for both processors at the same time.
        let file = app.with_extension(format!("{index}.entitlements"));
        let mut codesign = Command::new("codesign");
        codesign
            .args(["--force", "--sign", identity, "--options", "runtime"])
            .arg(if timestamp { "--timestamp" } else { "--timestamp=none" });
        if let Some(plist) = plist {
            files::write(&file, plist)?;
            codesign.arg("--entitlements").arg(&file);
        }
        sh.run(codesign.arg(part))?;
    }
    sh.run(
        Command::new("codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(app),
    )
}

/// The name of the local signing certificate. macOS ties granted permissions, such as folder access and the keychain's
/// "Always Allow", to the app's signature; with a certificate of its own, unlike an ad hoc signature, the app stays the
/// same app across rebuilds.
pub(crate) fn identity_name() -> String {
    format!("{BUNDLE_ID} Local Signing")
}

/// The local signing certificate's hash, which codesign takes in place of its name; the certificate is created in the
/// login keychain on first use.
pub(crate) fn signing_identity() -> Result<String, String> {
    signing_identity_named(&mut System, &identity_name())
}

fn signing_identity_named(sh: &mut dyn Shell, name: &str) -> Result<String, String> {
    if let Some(hash) = find_identity(sh, name)? {
        return Ok(hash);
    }
    let dir = std::env::temp_dir().join(format!("{BUNDLE_ID}-signing-{}", std::process::id()));
    files::create_private_dir(&dir)?;
    let created = create_identity(sh, &dir, name);
    let _ = std::fs::remove_dir_all(&dir);
    created?;
    find_identity(sh, name)?.ok_or_else(|| format!("the new certificate {name:?} cannot sign code"))
}

fn find_identity(sh: &mut dyn Shell, name: &str) -> Result<Option<String>, String> {
    let listed = sh.stdout(Command::new("security").args(["find-identity", "-p", "codesigning"]))?;
    Ok(identity_hash(&listed, name).map(str::to_string))
}

/// The hash of the first identity called `name` in the output of `security find-identity`. Signing by hash keeps
/// working when the keychain holds two certificates of that name, where codesign refuses the name as ambiguous.
pub(crate) fn identity_hash<'a>(listed: &'a str, name: &str) -> Option<&'a str> {
    let quoted = format!("\"{name}\"");
    listed.lines().find_map(|line| {
        let (_, entry) = line.trim().split_once(") ")?;
        let (hash, label) = entry.split_once(' ')?;
        (label == quoted || label.starts_with(&format!("{quoted} "))).then_some(hash)
    })
}

/// Creates a self-signed code signing certificate in the login keychain, working in `dir`.
pub(crate) fn create_identity(sh: &mut dyn Shell, dir: &Path, name: &str) -> Result<(), String> {
    let (key, cert, p12) = (dir.join("key.pem"), dir.join("cert.pem"), dir.join("identity.p12"));
    let password = format!(
        "{}{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos())
    );
    // The system's LibreSSL, since `security import` only reads PKCS#12 files with the older ciphers it writes.
    let openssl = "/usr/bin/openssl";
    sh.run(
        Command::new(openssl)
            .args(["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "7300"])
            .args(["-subj", &format!("/CN={name}")])
            .args(["-addext", "extendedKeyUsage=critical,codeSigning"])
            .args(["-addext", "keyUsage=critical,digitalSignature"])
            .arg("-keyout")
            .arg(&key)
            .arg("-out")
            .arg(&cert)
            .stderr(std::process::Stdio::null()),
    )?;
    sh.run(
        Command::new(openssl)
            .args(["pkcs12", "-export", "-inkey"])
            .arg(&key)
            .arg("-in")
            .arg(&cert)
            .arg("-out")
            .arg(&p12)
            .args(["-passout", &format!("pass:{password}")]),
    )?;
    sh.run(
        Command::new("security")
            .arg("import")
            .arg(&p12)
            .args(["-P", &password, "-T", "/usr/bin/codesign"]),
    )
}

/// Checks that every program in the app, its services' and Sparkle's included, carries the code for `processor` and
/// nothing else: without it the app would not start there.
pub(crate) fn check_processor(sh: &mut dyn Shell, app: &Path, processor: Processor) -> Result<(), String> {
    let mut programs = vec![executable(app)];
    programs.extend(SERVICES.iter().map(|service| service.executable(app)));
    programs.push(tool_server(app));
    programs.push(server_app::executable(app, Build::Distribution(processor)));
    if updates::framework(app).exists() {
        programs.extend(updates::sparkle_programs(app));
    }
    for program in programs {
        let listed = sh.stdout(Command::new("lipo").arg("-archs").arg(&program))?;
        if listed.trim() != processor.arch() {
            return Err(format!(
                "{} is built for {}, not for {} alone",
                program.display(),
                listed.trim(),
                processor.arch()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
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
}
