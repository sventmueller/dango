//! Sparkle, the updater only the distributed disk image carries, where releases are downloaded from, and the update
//! feed installed copies read.

use std::path::{Path, PathBuf};
use std::process::Command;

use ide_product::{BUNDLE_ID, NAME, UPDATE_PUBLIC_KEY};

use crate::*;

/// Sparkle's GitHub release, pinned by the checksum of its archive; the same as Splat's and Lowspeak's.
pub(crate) const SPARKLE_VERSION: &str = "2.11.1";

const SPARKLE_SHA256: &str = "d1ab0b72bb04127d1bc3c530a65521a69399149c772d18937e4b5a18a73ade98";

/// The public key of a dry run, while `UPDATE_PUBLIC_KEY` is empty.
const DRY_RUN_UPDATE_KEY: &str = "DRY-RUN-NO-UPDATE-KEY";

/// Where Sparkle's tools keep the private key in the login keychain: their service, and an account of the app's own,
/// named after the neutral identifier so a new display name keeps the key (E18).
const UPDATE_KEY_SERVICE: &str = "https://sparkle-project.org";
pub(crate) const UPDATE_KEY_ACCOUNT: &str = BUNDLE_ID;

/// Where the distribution's Sparkle looks for updates, and the public key every update must be signed with.
pub(crate) struct Feed<'a> {
    pub(crate) url: &'a str,
    pub(crate) key: &'a str,
}

/// The releases page in GitHub's layout: each release's files under `/download/v<version>/`, the newest one's under
/// `/latest/download/`.
pub(crate) const RELEASES: &str = "https://github.com/sventmueller/dango/releases";

const DRY_RUN_RELEASES: &str = "https://example.invalid/releases";

/// The feed's file name among a release's files.
pub(crate) const FEED: &str = "appcast.xml";

/// The releases page a run builds for.
pub(crate) fn releases(dry_run: bool) -> Result<&'static str, String> {
    match (RELEASES.is_empty(), dry_run) {
        (false, _) => Ok(RELEASES),
        (true, true) => Ok(DRY_RUN_RELEASES),
        (true, false) => Err("RELEASES in xtask/src/updates.rs is empty: name where releases are downloaded".into()),
    }
}

/// Where installed copies look for updates: the feed is a file of the newest release, so publishing a release
/// publishes the update.
pub(crate) fn feed_url(releases: &str) -> String {
    format!("{releases}/latest/download/{FEED}")
}

/// The product's name as its files begin, without spaces, which a download address would have to escape.
fn file_stem() -> String {
    NAME.replace(' ', "-")
}

/// The disk image's file name for `processor`.
pub(crate) fn image_name(version: &str, processor: Processor) -> String {
    image_file(version, processor.arch())
}

/// `image_name` with the architecture as text, for which the Cask has a placeholder.
pub(crate) fn image_file(version: &str, arch: &str) -> String {
    format!("{}-{version}-{arch}.dmg", file_stem())
}

/// The file name of the one disk image for both processors that the versions up to 1.0.55 have.
pub(crate) fn universal_image_name(version: &str) -> String {
    format!("{}-{version}.dmg", file_stem())
}

/// The file name under which the newest release has its disk image for `processor`, for links that stay the same.
pub(crate) fn latest_image_name(processor: Processor) -> String {
    format!("{}-{}.dmg", file_stem(), processor.arch())
}

/// Where the disk image of `version` for `processor` is downloaded from.
pub(crate) fn image_url(releases: &str, version: &str, processor: Processor) -> String {
    format!("{releases}/download/v{version}/{}", image_name(version, processor))
}

/// The file name of the delta update from `from` to `to` for `processor`.
pub(crate) fn delta_name(from: &str, to: &str, processor: Processor) -> String {
    format!("{}-{from}-{to}-{}.delta", file_stem(), processor.arch())
}

/// Where the delta update from `from` to `to` is downloaded from, among the files of the release `to`.
pub(crate) fn delta_url(releases: &str, from: &str, to: &str, processor: Processor) -> String {
    format!("{releases}/download/v{to}/{}", delta_name(from, to, processor))
}

/// The processor a delta update to `version` named `file` is for and the version it starts from, if `file` is one.
pub(crate) fn delta_source<'a>(file: &'a str, version: &str) -> Option<(Processor, &'a str)> {
    let rest = file.strip_prefix(&format!("{}-", file_stem()))?;
    Processor::ALL.into_iter().find_map(|processor| {
        let from = rest.strip_suffix(&format!("-{version}-{}.delta", processor.arch()))?;
        crate::is_version(from).then_some((processor, from))
    })
}

/// The feed attributes of a file a dry run does not sign: a placeholder signature, which a deploy refuses, and the
/// real length.
pub(crate) fn unsigned(file: &Path) -> Result<String, String> {
    let length = std::fs::metadata(file)
        .map_err(|e| format!("{}: {e}", file.display()))?
        .len();
    Ok(format!(
        "sparkle:edSignature=\"DRY-RUN-NOT-SIGNED\" length=\"{length}\""
    ))
}

/// Sparkle's release archive, downloaded once into target/, checked against its pinned checksum and unpacked: the
/// framework and the `bin/` tools that sign updates.
pub(crate) fn sparkle(sh: &mut dyn Shell) -> Result<PathBuf, String> {
    sparkle_in(sh, &target_dir())
}

/// `sparkle` with `target` in place of the target folder.
fn sparkle_in(sh: &mut dyn Shell, target: &Path) -> Result<PathBuf, String> {
    let dir = target.join(format!("sparkle-{SPARKLE_VERSION}"));
    if dir.join("Sparkle.framework").exists() {
        return Ok(dir);
    }
    files::create_dir_all(target)?;
    let archive = target.join(format!("Sparkle-{SPARKLE_VERSION}.tar.xz"));
    let url = format!(
        "https://github.com/sparkle-project/Sparkle/releases/download/{SPARKLE_VERSION}/Sparkle-{SPARKLE_VERSION}.tar.xz"
    );
    sh.run(
        Command::new("curl")
            .args(["-fsSL", "--proto", "=https", "--proto-redir", "=https", "-o"])
            .arg(&archive)
            .arg(&url),
    )?;
    let actual = sha256(sh, &archive)?;
    if actual != SPARKLE_SHA256 {
        files::remove_file(&archive)?;
        return Err(format!("{url} has checksum {actual}, expected {SPARKLE_SHA256}"));
    }
    let unpacking = target.join(format!("sparkle-{SPARKLE_VERSION}.partial"));
    if unpacking.exists() {
        files::remove_dir_all(&unpacking)?;
    }
    files::create_dir_all(&unpacking)?;
    sh.run(Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&unpacking))?;
    files::rename(&unpacking, &dir)?;
    files::remove_file(&archive)?;
    Ok(dir)
}

/// The framework inside a bundle.
pub(crate) fn framework(app: &Path) -> PathBuf {
    app.join("Contents/Frameworks/Sparkle.framework")
}

/// Sparkle's programs inside a bundle that carries it, the framework's own code first.
pub(crate) fn sparkle_programs(app: &Path) -> Vec<PathBuf> {
    let code = framework(app).join("Versions/B");
    vec![
        code.join("Sparkle"),
        code.join("Autoupdate"),
        code.join("Updater.app/Contents/MacOS/Updater"),
    ]
}

/// Puts the framework into the bundle at `app`, with the code for `processor` alone.
pub(crate) fn embed_sparkle(
    sh: &mut dyn Shell,
    app: &Path,
    sparkle: &Path,
    processor: Processor,
) -> Result<(), String> {
    let framework = framework(app);
    files::create_dir_all(framework.parent().ok_or("no Frameworks folder")?)?;
    sh.run(
        Command::new("ditto")
            .arg(sparkle.join("Sparkle.framework"))
            .arg(&framework),
    )?;
    // Only a sandboxed app needs Sparkle's XPC services (E2: the app has no sandbox).
    files::remove_dir_all(framework.join("Versions/B/XPCServices"))?;
    files::remove_file(framework.join("XPCServices"))?;
    for program in sparkle_programs(app) {
        sh.run(
            Command::new("lipo")
                .arg(&program)
                .args(["-thin", processor.arch(), "-output"])
                .arg(&program),
        )?;
    }
    Ok(())
}

/// Whether the login keychain holds an update signing key; asks only for the item's attributes, which needs no
/// permission, so no dialog comes up.
pub(crate) fn update_key_present(sh: &mut dyn Shell) -> bool {
    sh.status(
        Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                UPDATE_KEY_SERVICE,
                "-a",
                UPDATE_KEY_ACCOUNT,
            ])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null()),
    )
    .is_ok_and(|status| status.success())
}

/// Sparkle's tool that creates and shows the update signing key, where `sparkle` unpacks it in `target`.
pub(crate) fn generate_keys(target: &Path) -> PathBuf {
    target.join(format!("sparkle-{SPARKLE_VERSION}/bin/generate_keys"))
}

/// What to do about a missing key: create it in the keychain, if `present` says it is not there, then copy its public
/// half into `UPDATE_PUBLIC_KEY`.
pub(crate) fn missing_key(present: bool) -> String {
    let tool = generate_keys(&target_dir()).display().to_string();
    let copy = format!(
        "put the public key it prints into UPDATE_PUBLIC_KEY in crates/ide-product/src/lib.rs (`{tool} -p --account {UPDATE_KEY_ACCOUNT}` \
         prints it again)"
    );
    if present {
        format!("UPDATE_PUBLIC_KEY is empty: {copy}")
    } else {
        format!(
            "no update signing key under the keychain account {UPDATE_KEY_ACCOUNT}: create it with `{tool} --account \
             {UPDATE_KEY_ACCOUNT}`, keep a backup (`-x <file>`), then {copy}"
        )
    }
}

/// The public key a run builds with: in a dry run `UPDATE_PUBLIC_KEY` or a placeholder; otherwise `UPDATE_PUBLIC_KEY`, once the
/// login keychain holds its private half. macOS may ask once whether this copy of `generate_keys` may read it.
pub(crate) fn update_key(sh: &mut dyn Shell, dry_run: bool) -> Result<&'static str, String> {
    update_key_of(sh, dry_run, UPDATE_PUBLIC_KEY, &target_dir())
}

/// `update_key` with `public` in place of `UPDATE_PUBLIC_KEY` and Sparkle unpacked in `target`.
fn update_key_of(
    sh: &mut dyn Shell,
    dry_run: bool,
    public: &'static str,
    target: &Path,
) -> Result<&'static str, String> {
    if dry_run {
        return Ok(if public.is_empty() { DRY_RUN_UPDATE_KEY } else { public });
    }
    let present = update_key_present(sh);
    if !present || public.is_empty() {
        return Err(missing_key(present));
    }
    sparkle_in(sh, target)?;
    let key = sh.stdout(Command::new(generate_keys(target)).args(["-p", "--account", UPDATE_KEY_ACCOUNT]))?;
    if key.trim() != public {
        return Err(format!(
            "the keychain's update signing key {} under {UPDATE_KEY_ACCOUNT} is not UPDATE_PUBLIC_KEY {public}",
            key.trim()
        ));
    }
    Ok(public)
}

/// The EdDSA signature and length of `image` for the feed, with the app's own key, by the `sign_update` of the
/// Sparkle release unpacked in `sparkle`.
pub(crate) fn sign_update(sh: &mut dyn Shell, sparkle: &Path, image: &Path) -> Result<String, String> {
    let tool = sparkle.join("bin/sign_update");
    sh.stdout(Command::new(tool).args(["--account", UPDATE_KEY_ACCOUNT]).arg(image))
}

/// What the feed says about a release.
pub(crate) struct Entry<'a> {
    pub(crate) version: &'a str,
    /// The release date as RFC 822 wants it.
    pub(crate) date: &'a str,
    /// The notes in each language, English first, as Markdown.
    pub(crate) notes: &'a [(String, String)],
    pub(crate) downloads: &'a [Download<'a>],
}

/// What the feed offers the Macs with one processor.
pub(crate) struct Download<'a> {
    pub(crate) processor: Processor,
    /// The disk image's download address.
    pub(crate) url: String,
    /// The `sparkle:edSignature` and `length` attributes `sign_update` printed for the image.
    pub(crate) signature: &'a str,
    pub(crate) deltas: Vec<DeltaEntry<'a>>,
}

/// A delta update the feed offers beside the image.
pub(crate) struct DeltaEntry<'a> {
    /// The version it patches, as installed copies of it report it.
    pub(crate) from: &'a str,
    pub(crate) url: String,
    /// The `sparkle:edSignature` and `length` attributes `sign_update` printed for it.
    pub(crate) signature: &'a str,
}

fn check_signature(signature: &str) -> Result<(), String> {
    if !signature.starts_with("sparkle:edSignature=\"") || !signature.contains(" length=\"") {
        return Err(format!("sign_update printed {signature:?}"));
    }
    Ok(())
}

/// What an item of the feed says when only Macs with Apple Silicon may take it.
pub(crate) const APPLE_SILICON_ONLY: &str = "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>";

/// The update feed: an item for each processor with its disk image, EdDSA signature and length, the delta updates from
/// earlier versions, which Sparkle prefers when one starts from the installed version, and the notes in every language
/// there are notes in; Sparkle shows them in the language macOS picks for the app. Macs older than `MINIMUM_SYSTEM`
/// are not offered it.
///
/// Sparkle takes the first item of the newest version that the Mac meets the requirements of. The one for Apple Silicon
/// comes first and requires it; the one after it has no requirement, since Sparkle knows none for Intel.
pub(crate) fn appcast(entry: &Entry) -> Result<String, String> {
    let mut downloads: Vec<&Download> = entry.downloads.iter().collect();
    downloads.sort_by_key(|download| download.processor);
    if !downloads.iter().map(|download| download.processor).eq(Processor::ALL) {
        return Err("the feed needs exactly one download for each processor".into());
    }
    let descriptions = descriptions(entry.notes)?;
    let items = downloads
        .into_iter()
        .map(|download| item(entry, download, &descriptions))
        .collect::<Result<String, String>>()?;
    Ok(format!(
        r#"<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>{NAME}</title>
{items}  </channel>
</rss>
"#
    ))
}

/// The notes as the feed's items carry them, a `description` for each language.
fn descriptions(notes: &[(String, String)]) -> Result<String, String> {
    let mut descriptions = String::new();
    for (language, text) in notes {
        if text.contains("]]>") {
            return Err(format!(
                "the {language} notes contain ]]>, which would end the feed's text early"
            ));
        }
        descriptions.push_str(&format!(
            "      <description sparkle:format=\"markdown\" xml:lang=\"{language}\"><![CDATA[{}]]></description>\n",
            text.trim_end()
        ));
    }
    Ok(descriptions)
}

fn item(entry: &Entry, download: &Download, descriptions: &str) -> Result<String, String> {
    let Download {
        processor,
        url,
        signature,
        deltas: offered,
    } = download;
    check_signature(signature)?;
    let mut deltas = String::new();
    if !offered.is_empty() {
        deltas.push_str("      <sparkle:deltas>\n");
        for delta in offered {
            check_signature(delta.signature)?;
            deltas.push_str(&format!(
                "        <enclosure url=\"{}\" sparkle:deltaFrom=\"{}\" {} type=\"application/octet-stream\"/>\n",
                delta.url, delta.from, delta.signature
            ));
        }
        deltas.push_str("      </sparkle:deltas>\n");
    }
    let requirement = match processor {
        Processor::AppleSilicon => format!("      {APPLE_SILICON_ONLY}\n"),
        Processor::Intel => String::new(),
    };
    let (version, date) = (entry.version, entry.date);
    Ok(format!(
        r#"    <item>
      <title>{NAME} {version}</title>
      <pubDate>{date}</pubDate>
      <sparkle:version>{version}</sparkle:version>
      <sparkle:shortVersionString>{version}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>{MINIMUM_SYSTEM}</sparkle:minimumSystemVersion>
{requirement}{descriptions}      <enclosure url="{url}" {signature} type="application/octet-stream"/>
{deltas}    </item>
"#
    ))
}

/// The SHA-256 checksum of a file, in hex.
pub(crate) fn sha256(sh: &mut dyn Shell, path: &Path) -> Result<String, String> {
    let listed = sh.stdout(Command::new("shasum").args(["-a", "256"]).arg(path))?;
    listed
        .split_whitespace()
        .next()
        .map(str::to_string)
        .ok_or_else(|| format!("no checksum for {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn notes() -> Vec<(String, String)> {
        vec![("en".into(), "- New.\n".into()), ("de".into(), "- Neu.\n".into())]
    }

    const RELEASES_PAGE: &str = "https://h.example/releases";

    fn download(processor: Processor, deltas: Vec<DeltaEntry<'static>>) -> Download<'static> {
        Download {
            processor,
            url: image_url(RELEASES_PAGE, "1.0.4", processor),
            signature: "sparkle:edSignature=\"c2ln\" length=\"42\"",
            deltas,
        }
    }

    fn feed(notes: &[(String, String)], downloads: &[Download]) -> Result<String, String> {
        appcast(&Entry {
            version: "1.0.4",
            date: "Sat, 07 Nov 2026 12:00:00 +0000",
            notes,
            downloads,
        })
    }

    #[test]
    fn the_feed_offers_the_signed_images_with_their_notes_in_each_language() {
        let both = || Processor::ALL.map(|processor| download(processor, Vec::new()));
        let written = feed(&notes(), &both()).unwrap();
        assert!(!written.contains("sparkle:deltas"));
        for arch in ["arm64", "x86_64"] {
            assert!(written.contains(&format!(
                "<enclosure url=\"{RELEASES_PAGE}/download/v1.0.4/{NAME}-1.0.4-{arch}.dmg\" \
                 sparkle:edSignature=\"c2ln\" length=\"42\" type=\"application/octet-stream\"/>"
            )));
        }
        for part in [
            "<sparkle:version>1.0.4</sparkle:version>",
            "<sparkle:minimumSystemVersion>14.0</sparkle:minimumSystemVersion>",
            "      <description sparkle:format=\"markdown\" xml:lang=\"en\"><![CDATA[- New.]]></description>\n\
             \x20     <description sparkle:format=\"markdown\" xml:lang=\"de\"><![CDATA[- Neu.]]></description>\n",
        ] {
            assert_eq!(written.matches(part).count(), 2, "{part}");
        }
        let mut unsigned = both();
        unsigned[1].signature = "ERROR: no key";
        assert!(feed(&notes(), &unsigned).is_err());
        assert!(feed(&[("en".to_string(), "a ]]> b".to_string())], &both()).is_err());
    }

    #[test]
    fn the_item_for_apple_silicon_comes_first_and_alone_requires_it() {
        let swapped = [Processor::Intel, Processor::AppleSilicon].map(|processor| download(processor, Vec::new()));
        let written = feed(&notes(), &swapped).unwrap();
        let items: Vec<&str> = written.split("<item>").skip(1).collect();
        assert_eq!(items.len(), 2);
        assert!(items[0].contains("-arm64.dmg") && items[0].contains(APPLE_SILICON_ONLY));
        assert!(items[1].contains("-x86_64.dmg") && !items[1].contains("hardwareRequirements"));
        assert!(
            feed(&notes(), &swapped[..1]).is_err(),
            "a processor without a download would get none or the other's"
        );
    }

    #[test]
    fn the_feed_offers_each_delta_from_the_version_it_patches() {
        let deltas = |processor: Processor, signature: &'static str| {
            ["1.0.3", "1.0.2"]
                .map(|from| DeltaEntry {
                    from,
                    url: delta_url(RELEASES_PAGE, from, "1.0.4", processor),
                    signature,
                })
                .into()
        };
        let signed = "sparkle:edSignature=\"ZDM=\" length=\"7\"";
        let written = feed(&notes(), &Processor::ALL.map(|p| download(p, deltas(p, signed)))).unwrap();
        for processor in Processor::ALL {
            assert!(written.contains(&format!(
                "      <sparkle:deltas>\n        <enclosure url=\"{RELEASES_PAGE}/download/v1.0.4/{}\" \
                 sparkle:deltaFrom=\"1.0.3\" {signed} type=\"application/octet-stream\"/>\n",
                delta_name("1.0.3", "1.0.4", processor)
            )));
        }
        assert_eq!(written.matches("sparkle:deltaFrom=\"1.0.2\"").count(), 2);
        assert!(written.contains("      </sparkle:deltas>\n    </item>"));
        assert!(feed(&notes(), &Processor::ALL.map(|p| download(p, deltas(p, "ERROR")))).is_err());
    }

    #[test]
    fn a_delta_is_known_by_its_name() {
        for processor in Processor::ALL {
            let name = delta_name("1.0.3", "1.0.4", processor);
            assert!(!name.contains(' '));
            assert_eq!(delta_source(&name, "1.0.4"), Some((processor, "1.0.3")));
            assert_eq!(delta_source(&name, "1.0.5"), None);
            assert_eq!(delta_source(&image_name("1.0.4", processor), "1.0.4"), None);
            assert_eq!(delta_source(&delta_name("x", "1.0.4", processor), "1.0.4"), None);
        }
    }

    #[test]
    fn the_app_signs_its_updates_with_a_key_of_its_own() {
        assert_eq!(UPDATE_KEY_ACCOUNT, BUNDLE_ID);
        assert_ne!(
            UPDATE_KEY_ACCOUNT, "ed25519",
            "the shared default account is Splat's and Lowspeak's"
        );
        assert!(!UPDATE_KEY_ACCOUNT.to_lowercase().contains(&NAME.to_lowercase()));
        assert_ne!(
            UPDATE_PUBLIC_KEY, "21sUy80rKTKlgQLPk+T7UrAkoqVQ+VV+6rfHKVAL4EU=",
            "Splat's and Lowspeak's key"
        );
        let expected = if UPDATE_PUBLIC_KEY.is_empty() {
            DRY_RUN_UPDATE_KEY
        } else {
            UPDATE_PUBLIC_KEY
        };
        assert_eq!(update_key(&mut System, true).unwrap(), expected);
        let create = missing_key(false);
        assert!(
            create.contains(&format!("generate_keys --account {BUNDLE_ID}`")),
            "{create}"
        );
        assert!(create.contains("UPDATE_PUBLIC_KEY in crates/ide-product/src/lib.rs"));
        assert!(!missing_key(true).contains("create it"));
    }

    use crate::shell::fake::{Fake, arg, scratch};

    /// curl, shasum and tar as they behave for Sparkle's archive whose checksum is `checksum`.
    fn serving(checksum: &'static str) -> impl FnMut(&Command, &str) -> (i32, String) {
        move |cmd: &Command, line: &str| match line.split(' ').next() {
            Some("curl") => {
                std::fs::write(arg(cmd, Some("-o")), "archive").unwrap();
                (0, String::new())
            }
            Some("shasum") => (0, format!("{checksum}  archive\n")),
            Some("tar") => {
                std::fs::create_dir_all(arg(cmd, Some("-C")).join("Sparkle.framework")).unwrap();
                (0, String::new())
            }
            _ => (0, String::new()),
        }
    }

    #[test]
    fn sparkle_is_downloaded_once_checked_against_its_checksum_and_unpacked() {
        let target = scratch("sparkle-download");
        let mut sh = Fake::new(serving(SPARKLE_SHA256));
        let dir = sparkle_in(&mut sh, &target).unwrap();
        assert_eq!(dir, target.join(format!("sparkle-{SPARKLE_VERSION}")));
        assert!(dir.join("Sparkle.framework").is_dir());
        let archive = target.join(format!("Sparkle-{SPARKLE_VERSION}.tar.xz"));
        assert!(!archive.exists() && !target.join(format!("sparkle-{SPARKLE_VERSION}.partial")).exists());
        assert!(sh.commands[0].starts_with("curl -fsSL --proto =https --proto-redir =https -o"));
        assert!(sh.commands[0].ends_with(&format!("{SPARKLE_VERSION}/Sparkle-{SPARKLE_VERSION}.tar.xz")));
        assert_eq!(sh.commands.len(), 3);
        assert_eq!(sparkle_in(&mut sh, &target).unwrap(), dir);
        assert_eq!(sh.commands.len(), 3, "an unpacked release is not downloaded again");
        std::fs::remove_dir_all(target).unwrap();

        let target = scratch("sparkle-tampered");
        let mut sh = Fake::new(serving("0bad"));
        let failed = sparkle_in(&mut sh, &target).unwrap_err();
        assert!(
            failed.ends_with(&format!("has checksum 0bad, expected {SPARKLE_SHA256}")),
            "{failed}"
        );
        assert!(!target.join(format!("Sparkle-{SPARKLE_VERSION}.tar.xz")).exists());
        assert!(sh.of("tar").is_empty());
        std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn the_embedded_framework_leaves_out_the_xpc_services_of_sandboxed_apps() {
        let dir = scratch("sparkle-embed");
        let app = dir.join("A.app");
        let mut sh = Fake::new(|cmd: &Command, line: &str| {
            if line.starts_with("lipo") {
                return (0, String::new());
            }
            let framework = arg(cmd, None);
            std::fs::create_dir_all(framework.join("Versions/B/XPCServices/Installer.xpc")).unwrap();
            std::fs::create_dir_all(framework.join("Versions/B/Autoupdate")).unwrap();
            std::fs::write(framework.join("XPCServices"), "link").unwrap();
            (0, String::new())
        });
        embed_sparkle(&mut sh, &app, &dir.join("sparkle"), Processor::Intel).unwrap();
        let framework = framework(&app);
        assert_eq!(
            sh.commands[0],
            format!(
                "ditto {} {}",
                dir.join("sparkle/Sparkle.framework").display(),
                framework.display()
            )
        );
        let thinned = sparkle_programs(&app)
            .iter()
            .map(|program| program.display().to_string())
            .map(|program| format!("lipo {program} -thin x86_64 -output {program}"))
            .collect::<Vec<_>>();
        assert_eq!(sh.commands[1..], thinned);
        assert!(framework.join("Versions/B/Autoupdate").exists());
        assert!(!framework.join("Versions/B/XPCServices").exists() && !framework.join("XPCServices").exists());
        assert_eq!(sparkle_programs(&app)[0], framework.join("Versions/B/Sparkle"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_notarized_release_needs_the_keychains_key_to_be_the_published_one() {
        let target = scratch("sparkle-key");
        std::fs::create_dir_all(target.join(format!("sparkle-{SPARKLE_VERSION}/Sparkle.framework"))).unwrap();
        let answering = |present: i32, key: &'static str| {
            move |_: &Command, line: &str| {
                if line.starts_with("security find-generic-password") {
                    (present, String::new())
                } else {
                    (0, format!("{key}\n"))
                }
            }
        };
        let mut sh = Fake::new(answering(0, "PUBLIC"));
        assert_eq!(update_key_of(&mut sh, false, "PUBLIC", &target).unwrap(), "PUBLIC");
        assert_eq!(
            sh.commands[1],
            format!("{} -p --account {BUNDLE_ID}", generate_keys(&target).display())
        );
        let mut other = Fake::new(answering(0, "OTHER"));
        let wrong = update_key_of(&mut other, false, "PUBLIC", &target).unwrap_err();
        assert!(
            wrong.starts_with("the keychain's update signing key OTHER under"),
            "{wrong}"
        );
        let mut absent = Fake::new(answering(44, ""));
        assert_eq!(
            update_key_of(&mut absent, false, "PUBLIC", &target).unwrap_err(),
            missing_key(false)
        );
        let mut unpublished = Fake::new(answering(0, ""));
        assert_eq!(
            update_key_of(&mut unpublished, false, "", &target).unwrap_err(),
            missing_key(true)
        );
        assert_eq!(
            update_key_of(&mut unpublished, true, "", &target).unwrap(),
            DRY_RUN_UPDATE_KEY
        );
        assert_eq!(
            update_key_of(&mut unpublished, true, "PUBLIC", &target).unwrap(),
            "PUBLIC"
        );

        let mut signer = Fake::new(|_: &Command, _: &str| (0, "sparkle:edSignature=\"x\" length=\"1\"\n".into()));
        let signed = sign_update(&mut signer, &target, Path::new("/i.dmg")).unwrap();
        assert_eq!(signed, "sparkle:edSignature=\"x\" length=\"1\"\n");
        assert_eq!(
            signer.commands,
            [format!(
                "{} --account {BUNDLE_ID} /i.dmg",
                target.join("bin/sign_update").display()
            )]
        );
        let mut empty = Fake::new(|_: &Command, _: &str| (0, String::new()));
        assert_eq!(
            sha256(&mut empty, Path::new("/i.dmg")).unwrap_err(),
            "no checksum for /i.dmg"
        );
        std::fs::remove_dir_all(target).unwrap();
    }

    #[test]
    fn a_release_is_built_for_real_only_once_its_address_is_known() {
        assert_eq!(
            releases(true).unwrap(),
            if RELEASES.is_empty() {
                DRY_RUN_RELEASES
            } else {
                RELEASES
            }
        );
        assert_eq!(releases(false).is_err(), RELEASES.is_empty());
        assert_eq!(
            feed_url("https://h.example/r"),
            "https://h.example/r/latest/download/appcast.xml"
        );
        assert!(universal_image_name("1.2.3").ends_with("-1.2.3.dmg"));
        let latest = Processor::ALL.map(latest_image_name);
        assert!(
            latest[0].ends_with("-arm64.dmg") && latest[1].ends_with("-x86_64.dmg"),
            "{latest:?}"
        );
    }
}
