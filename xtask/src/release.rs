//! The release (E2, E558): the distribution for Apple Silicon and the one for Intel, each signed with the hardened
//! runtime, packed into a disk image of its own with a link to /Applications and offered by the update feed, with delta
//! updates from the versions before, and by the Homebrew Cask to the Macs with its processor.
//!
//! A dry run, the default, does all of it on this Mac: it signs with the local certificate and without the secure
//! timestamp, leaves notarization, stapling and the EdDSA signature out, writes into `target/release-dry-run/` and
//! leaves the version alone; nothing goes to Apple or anywhere else. `--notarize` signs with the Developer ID, has Apple
//! notarize the apps and the images, staples them, signs the images for Sparkle with the keychain's key and writes the
//! release into `dist/`. Only deploy changes the version and uploads the release; adding the Cask to a tap stays manual.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;

use ide_product::NAME;

use crate::disk_image::disk_image;
use crate::updates::{Download, Entry, appcast, image_name, image_url};
use crate::*;

/// What a run does.
pub(crate) struct Options {
    /// Signs with the Developer ID and sends the app and the image to Apple's notary service.
    pub(crate) notarize: bool,
    /// Has Finder lay out the image's window, which opens it on screen; a notarized release always does.
    pub(crate) layout: bool,
    /// From how many versions before it makes delta updates, which take minutes each.
    pub(crate) deltas: usize,
}

/// What the release brings, written by hand before a notarized run.
const NOTES: &str = "RELEASE_NOTES.md";

/// The folder with one subfolder per other interface language, which holds `NOTES` in that language beside the README.
const TRANSLATED_NOTES: &str = "assets/readme";

/// Where the notes in `language`, other than English, are written.
fn translated_notes(language: &str) -> String {
    format!("{TRANSLATED_NOTES}/{language}/{NOTES}")
}

/// How notes waiting for the owner's review begin: an HTML comment, which a notarized release refuses and a dry run
/// leaves out of the feed.
const DRAFT: &str = "<!-- DRAFT";

/// Builds the release of the checkout's version and returns the folder that holds the disk images, its notes, the feed
/// and the Cask.
pub(crate) fn release(options: Options) -> Result<PathBuf, String> {
    let version = &version()?;
    let sh: &mut dyn Shell = &mut System;
    let dry_run = !options.notarize;
    let releases = updates::releases(dry_run)?;
    let homepage = cask::homepage(dry_run)?;
    let out = if dry_run {
        target_dir().join("release-dry-run")
    } else {
        root().join("dist")
    };
    // A dry run may repeat itself.
    let previous_feed = (!dry_run).then(|| previous_feed(&out, version)).flatten();
    let notes = notes(&root(), dry_run, previous_feed.as_deref())?;
    let (identity, name) = if dry_run {
        print!("{}", preflight(sh));
        (signing_identity()?, identity_name())
    } else {
        developer_id(sh)?
    };
    let key = updates::update_key(sh, dry_run)?;
    let login = notary::Login::of_this_mac();
    if !dry_run {
        notary::check_login(sh, &login)?;
    }
    check_translations(sh)?;
    let sources = Processor::ALL
        .into_iter()
        .map(|processor| {
            if options.deltas == 0 {
                return Ok(Vec::new());
            }
            let folders = (&*root().join("dist"), &*deltas_work(processor));
            delta::sources(sh, version, options.deltas, dry_run, processor, folders)
        })
        .collect::<Result<Vec<_>, String>>()?;
    let feed = updates::feed_url(releases);
    let apps = assemble_distribution(version, &updates::Feed { url: &feed, key })?;
    for (_, app) in &apps {
        // Measured without the signature. A release only warns; `cargo xtask ci` fails for the same measurement.
        if let Err(grown) = crate::size::check(app, None) {
            println!("warning: {grown}");
        }
    }
    println!("signing {version} with {name}");
    let sparkle = updates::sparkle(sh)?;
    let finder = Mutex::new(());
    let signing = Signing {
        identity: &identity,
        notarize: options.notarize,
        layout: options.layout.then_some(&finder),
        login: &login,
        sparkle: &sparkle,
    };
    let packed = package_all(version, &apps, &sources, &signing)?;
    publish(
        sh,
        &out,
        dry_run,
        &Published {
            version,
            packed: &packed,
            releases,
            homepage,
            notes: &notes,
        },
    )?;
    for processor in Processor::ALL {
        let symbols = keep_dsyms(sh, &out, version, processor)?;
        println!("debug symbols in {}", symbols.display());
    }
    Ok(out)
}

fn deltas_work(processor: Processor) -> PathBuf {
    target_dir().join("release-deltas").join(processor.arch())
}

/// Copies the debug symbols of the programs distributed for `processor` beside the release, outside the image, where
/// crash reports of this version are symbolicated from: `<out>/<NAME>-<version>-<arch>-dSYMs/<program>.dSYM`.
fn keep_dsyms(sh: &mut dyn Shell, out: &Path, version: &str, processor: Processor) -> Result<PathBuf, String> {
    let kept = out.join(format!("{NAME}-{version}-{}-dSYMs", processor.arch()));
    for name in program_names() {
        sh.run(
            Command::new("ditto")
                .arg(mac_dsym(processor, name))
                .arg(kept.join(format!("{name}.dSYM"))),
        )?;
    }
    Ok(kept)
}

/// How `package` signs and checks the release.
struct Signing<'a> {
    identity: &'a str,
    /// Signs with the secure timestamp, has Apple notarize the app and the image and signs the image for Sparkle.
    notarize: bool,
    /// Has Finder lay out the image's window, one image at a time: it finds the mounted image by its volume's name, which
    /// is the same for both processors.
    layout: Option<&'a Mutex<()>>,
    login: &'a notary::Login,
    /// The unpacked Sparkle release, whose `sign_update` signs the image.
    sparkle: &'a Path,
}

/// The disk image for one processor with what the feed says about it.
#[derive(Debug)]
struct Packed {
    processor: Processor,
    image: PathBuf,
    /// The feed attributes with the image's signature and length.
    signature: String,
    deltas: Vec<delta::Delta>,
}

/// Packs the apps at the same time, since most of it is waiting for Apple, each with the deltas from its `sources`.
fn package_all(
    version: &str,
    apps: &[(Processor, PathBuf)],
    sources: &[Vec<delta::Source>],
    signing: &Signing,
) -> Result<Vec<Packed>, String> {
    std::thread::scope(|scope| {
        let running: Vec<_> = apps
            .iter()
            .zip(sources)
            .map(|((processor, app), sources)| {
                scope.spawn(move || {
                    let made = delta::Made {
                        version,
                        processor: *processor,
                        sparkle: signing.sparkle,
                        sign: signing.notarize,
                        work: &deltas_work(*processor),
                    };
                    let (image, signature, deltas) = package(&mut System, app, *processor, signing, |image| {
                        delta::create(&mut System, image, sources, &made)
                    })
                    .map_err(|why| format!("{}: {why}", processor.arch()))?;
                    Ok(Packed {
                        processor: *processor,
                        image,
                        signature: signature.trim().to_string(),
                        deltas,
                    })
                })
            })
            .collect();
        running
            .into_iter()
            .map(|packing| {
                packing
                    .join()
                    .map_err(|_| "packing a disk image panicked".to_string())?
            })
            .collect()
    })
}

/// Signs the assembled app, packs it into the disk image, signs and checks that, and returns it with the signature
/// and length the feed offers it with, and with what `beside` made of the image while Apple's notary service had it.
fn package<T: Send>(
    sh: &mut dyn Shell,
    app: &Path,
    processor: Processor,
    signing: &Signing,
    beside: impl FnOnce(&Path) -> Result<T, String> + Send,
) -> Result<(PathBuf, String, T), String> {
    check_processor(sh, app, processor)?;
    // Only the Developer ID matches the profile that grants iCloud; a dry run's local certificate cannot carry it.
    let cloud = signing.notarize.then(crate::icloud::Grant::release);
    sign(
        sh,
        app,
        signing.identity,
        Build::Distribution(processor),
        signing.notarize,
        cloud.as_ref(),
    )?;
    if signing.notarize {
        notary::notarize_app(sh, signing.login, app)?;
    }
    let image = disk_image(sh, app, signing.layout)?;
    sh.run(
        Command::new("codesign")
            .args(["--force", "--sign", signing.identity])
            .arg(if signing.notarize {
                "--timestamp"
            } else {
                "--timestamp=none"
            })
            .arg(&image),
    )?;
    check_image(sh, &image, &app.with_extension("mount"), processor)?;
    if !signing.notarize {
        // Sparkle's tool would need the private key from the keychain; the length is real, the signature not.
        let signature = updates::unsigned(&image)?;
        let made = beside(&image)?;
        return Ok((image, signature, made));
    }
    // Stapling writes to the image, so what reads it has to be done before.
    let made = std::thread::scope(|scope| {
        let beside = scope.spawn(|| beside(&image));
        let notarized = notary::notarize(sh, signing.login, &image);
        let made = beside
            .join()
            .map_err(|_| "the work beside the notary service panicked")?;
        notarized.and(made)
    })?;
    sh.run(Command::new("xcrun").args(["stapler", "staple"]).arg(&image))?;
    assess(sh, &image)?;
    let signature = updates::sign_update(sh, signing.sparkle, &image)?;
    Ok((image, signature, made))
}

/// What a notarized release needs from this Mac and the owner, and whether it is there, for a dry run to print. Asks
/// the keychain only for items' attributes and Apple for nothing.
fn preflight(sh: &mut dyn Shell) -> String {
    let mark = |ok: bool| if ok { "ok     " } else { "MISSING" };
    let developer = developer_id(sh);
    let key_present = updates::update_key_present(sh);
    [
        "dry run; a release with --notarize needs:".to_string(),
        format!(
            "  {} Developer ID Application certificate{}",
            mark(developer.is_ok()),
            developer.map(|(_, name)| format!(": {name}")).unwrap_or_default()
        ),
        "  ?       notarization login (checked by a notarized run, which asks Apple)".to_string(),
        format!(
            "  {} Sparkle update key of the app's own under the keychain account {} (`{} --account {}` creates it)",
            mark(key_present),
            updates::UPDATE_KEY_ACCOUNT,
            updates::generate_keys(&target_dir()).display(),
            updates::UPDATE_KEY_ACCOUNT
        ),
        format!(
            "  {} UPDATE_PUBLIC_KEY in crates/ide-product/src/lib.rs, the public half of that key",
            mark(!ide_product::UPDATE_PUBLIC_KEY.is_empty())
        ),
        format!(
            "  {} RELEASES in xtask/src/updates.rs",
            mark(!updates::RELEASES.is_empty())
        ),
        format!("  {} HOMEPAGE in xtask/src/cask.rs", mark(!cask::HOMEPAGE.is_empty())),
        format!(
            "  {} {NOTES} and {TRANSLATED_NOTES}/<language>/{NOTES}",
            mark(root().join(NOTES).exists())
        ),
    ]
    .map(|line| line + "\n")
    .concat()
}

/// Runs the translation test with the check of every interface language on, which `make check` leaves out, as a test of
/// xtask, since building the app's tests takes minutes; a release stops on a missing or stale text before the build for
/// both processors.
fn check_translations(sh: &mut dyn Shell) -> Result<(), String> {
    println!("checking that every interface language translates every text");
    sh.run(&mut translation_test()).map_err(|e| {
        format!(
            "{e}\nthe interface is not translated completely; the test's output above names each text, and \
             `IDE_I18N_RELEASE=1 cargo test --package xtask --test translations` runs it again"
        )
    })
}

/// `tests/translations.rs` with all languages, whatever `IDE_I18N_LANGUAGES` of the caller's shell names.
fn translation_test() -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = Command::new(cargo);
    command
        .current_dir(root())
        .args(["test", "--package", "xtask", "--test", "translations"])
        .env("IDE_I18N_RELEASE", "1")
        .env_remove("IDE_I18N_LANGUAGES");
    command
}

/// The notes in English from `NOTES`, then in each other interface language from `TRANSLATED_NOTES`. A notarized
/// release needs every one of them, reviewed and new since `previous_feed`, and names all that are missing at once; a
/// dry run makes do with what there is and says what is missing or still a draft.
fn notes(root: &Path, dry_run: bool, previous_feed: Option<&str>) -> Result<Vec<(String, String)>, String> {
    let languages = languages(&root.join("resources"))?;
    let others = languages
        .iter()
        .filter(|l| *l != "en")
        .map(|l| (l.clone(), translated_notes(l)));
    let (mut notes, mut missing) = (Vec::new(), Vec::new());
    for (language, file) in std::iter::once(("en".to_string(), NOTES.to_string())).chain(others) {
        let Ok(written) = std::fs::read_to_string(root.join(&file)) else {
            missing.push(language);
            continue;
        };
        let (text, draft) = without_draft(&written);
        if draft && !dry_run {
            return Err(format!(
                "{file} is still a draft: review it, then delete the comment it begins with ({DRAFT} …)"
            ));
        }
        if draft {
            println!("dry run with {file}, still a draft");
        }
        notes.push((language, checked_notes(&file, text, previous_feed)?));
    }
    if !missing.is_empty() {
        let list = missing.join(", ");
        if !dry_run {
            return Err(format!(
                "release notes missing for {list}; the update dialog shows them in every interface language: write \
                 {NOTES} for en and {TRANSLATED_NOTES}/<language>/{NOTES} for the others"
            ));
        }
        println!("dry run without release notes for {list}");
    }
    if notes.first().is_none_or(|(language, _)| language != "en") {
        notes.insert(0, ("en".to_string(), "Dry run.\n".to_string()));
    }
    Ok(notes)
}

/// `written` without the draft comment it begins with, and whether it had one.
fn without_draft(written: &str) -> (&str, bool) {
    let trimmed = written.trim_start();
    if !trimmed.starts_with(DRAFT) {
        return (written, false);
    }
    match trimmed.find("-->") {
        Some(end) => (&trimmed[end + 3..], true),
        None => ("", true),
    }
}

/// The feed of the release before `version`, which only `dist` holds. Until a deploy first kept it apart, it is the feed
/// built last, unless an attempt at `version` itself wrote that.
fn previous_feed(dist: &Path, version: &str) -> Option<String> {
    let read = |name: &str| std::fs::read_to_string(dist.join(name)).ok();
    read(updates::PUBLISHED_FEED).or_else(|| {
        read(updates::FEED).filter(|feed| !feed.contains(&format!("<sparkle:version>{version}</sparkle:version>")))
    })
}

/// The notes written in `file`, neither empty nor those of the release before.
fn checked_notes(file: &str, written: &str, previous_feed: Option<&str>) -> Result<String, String> {
    let written = written.trim();
    if written.is_empty() {
        return Err(format!("{file} is empty; write what this release brings"));
    }
    if previous_feed.is_some_and(|feed| feed.contains(written)) {
        return Err(format!("{file} still holds the notes of the previous release"));
    }
    Ok(format!("{written}\n"))
}

/// Hash and name of the first valid Developer ID Application certificate, which notarization requires.
fn developer_id(sh: &mut dyn Shell) -> Result<(String, String), String> {
    let listed = sh.stdout(Command::new("security").args(["find-identity", "-v", "-p", "codesigning"]))?;
    first_developer_id(&listed).ok_or_else(|| "no Developer ID Application certificate in the keychain".into())
}

/// The first Developer ID Application identity in the output of `security find-identity -v`.
fn first_developer_id(listed: &str) -> Option<(String, String)> {
    listed.lines().find_map(|line| {
        let name = line.split('"').nth(1)?;
        let hash = line.split_whitespace().nth(1)?;
        name.starts_with("Developer ID Application:")
            .then(|| (hash.to_string(), name.to_string()))
    })
}

/// Gatekeeper's verdict on the stapled image, as a Mac that downloaded it gives it.
fn assess(sh: &mut dyn Shell, image: &Path) -> Result<(), String> {
    sh.run(
        Command::new("spctl")
            .args([
                "--assess",
                "--type",
                "open",
                "--context",
                "context:primary-signature",
                "--verbose",
            ])
            .arg(image),
    )
}

/// Checks the image as far as this Mac can on its own: it is intact, and the app in it is signed, built for `processor` alone and
/// beside a link to /Applications. Mounted without showing up in the Finder.
fn check_image(sh: &mut dyn Shell, image: &Path, mount: &Path, processor: Processor) -> Result<(), String> {
    sh.run(Command::new("hdiutil").arg("verify").arg(image).stdout(Stdio::null()))?;
    if mount.exists() {
        let _ = sh.run(
            Command::new("hdiutil")
                .args(["detach", "-force"])
                .arg(mount)
                .stdout(Stdio::null()),
        );
    }
    files::create_dir_all(mount)?;
    sh.run(
        Command::new("hdiutil")
            .args([
                "attach",
                "-readonly",
                "-nobrowse",
                "-noverify",
                "-noautoopen",
                "-mountpoint",
            ])
            .arg(mount)
            .arg(image)
            .stdout(Stdio::null()),
    )?;
    let app = mount.join(format!("{NAME}.app"));
    let mut checked = || {
        sh.run(
            Command::new("codesign")
                .args(["--verify", "--deep", "--strict"])
                .arg(&app),
        )?;
        check_processor(sh, &app, processor)?;
        let link = std::fs::read_link(mount.join("Applications")).map_err(|e| format!("Applications link: {e}"))?;
        if link != Path::new("/Applications") {
            return Err(format!("the Applications link leads to {}", link.display()));
        }
        Ok(())
    };
    let checked = checked();
    sh.run(Command::new("hdiutil").arg("detach").arg(mount).stdout(Stdio::null()))?;
    checked
}

/// What goes into the release folder.
struct Published<'a> {
    version: &'a str,
    /// In the order of `Processor::ALL`.
    packed: &'a [Packed],
    releases: &'a str,
    homepage: &'a str,
    notes: &'a [(String, String)],
}

/// Writes the images, the deltas, the English notes, the feed and the Cask into `out`, a dry run's emptied first, and checks the
/// feed is well-formed XML and the Cask valid Ruby.
fn publish(sh: &mut dyn Shell, out: &Path, dry_run: bool, release: &Published) -> Result<(), String> {
    if dry_run && out.exists() {
        files::remove_dir_all(out)?;
    }
    files::create_dir_all(out)?;
    let mut downloads = Vec::new();
    let mut checksums = Vec::new();
    for packed in release.packed {
        let image = out.join(image_name(release.version, packed.processor));
        // Copied rather than renamed: target/ may be a link to another volume.
        files::copy(&packed.image, &image)?;
        files::remove_file(&packed.image)?;
        checksums.push(updates::sha256(sh, &image)?);
        let of = (release.version, packed.processor);
        downloads.push(Download {
            processor: packed.processor,
            url: image_url(release.releases, release.version, packed.processor),
            signature: &packed.signature,
            deltas: delta::place(out, of, release.releases, &packed.deltas)?,
        });
    }
    let [arm, intel] = checksums.as_slice() else {
        return Err("a release needs one disk image for each processor".into());
    };
    let english = release.notes.first().map_or("", |(_, text)| text.as_str());
    files::write(out.join(format!("{NAME}-{}.md", release.version)), english)?;
    let date = sh.stdout(
        Command::new("date")
            .env("LC_ALL", "C")
            .args(["-u", "+%a, %d %b %Y %H:%M:%S +0000"]),
    )?;
    let feed = appcast(&Entry {
        version: release.version,
        date: date.trim(),
        notes: release.notes,
        downloads: &downloads,
    })?;
    let feed_file = out.join(updates::FEED);
    files::write(&feed_file, feed)?;
    sh.run(Command::new("xmllint").arg("--noout").arg(&feed_file))?;
    let cask_file = out.join(cask::file_name());
    files::write(
        &cask_file,
        cask::cask(&cask::Release {
            version: release.version,
            arm,
            intel,
            releases: release.releases,
            homepage: release.homepage,
        }),
    )?;
    sh.run(Command::new("ruby").arg("-c").arg(&cask_file).stdout(Stdio::null()))
}

#[cfg(test)]
#[path = "release_tests.rs"]
mod package_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_notes_must_be_new_and_not_empty() {
        assert_eq!(checked_notes(NOTES, "- New.\n\n", None).unwrap(), "- New.\n");
        assert!(checked_notes(NOTES, " \n", None).is_err());
        let feed = "<![CDATA[- New.]]>";
        let stale = checked_notes(&translated_notes("de"), "- New.\n", Some(feed)).unwrap_err();
        assert!(stale.contains("assets/readme/de/RELEASE_NOTES.md"), "{stale}");
        assert!(checked_notes(NOTES, "- Newer.\n", Some(feed)).is_ok());
    }

    #[test]
    fn new_notes_are_compared_with_the_published_release_not_with_a_failed_attempt() {
        let dist = crate::shell::fake::scratch("release-previous-feed");
        let feed = |version: &str| format!("<sparkle:version>{version}</sparkle:version>");
        assert_eq!(previous_feed(&dist, "0.1.2"), None);
        files::write(dist.join(updates::FEED), feed("0.1.1")).unwrap();
        assert_eq!(previous_feed(&dist, "0.1.2"), Some(feed("0.1.1")));
        files::write(dist.join(updates::FEED), feed("0.1.2")).unwrap();
        assert_eq!(previous_feed(&dist, "0.1.2"), None, "the attempt before");
        files::write(dist.join(updates::PUBLISHED_FEED), feed("0.1.0")).unwrap();
        assert_eq!(previous_feed(&dist, "0.1.2"), Some(feed("0.1.0")));
        files::remove_dir_all(&dist).unwrap();
    }

    #[test]
    fn a_draft_comment_is_left_out_and_marked() {
        let draft = "<!-- DRAFT for review,\nover two lines. -->\nVibeedit 0.1.0 is the first release.\n";
        assert_eq!(without_draft(draft), ("\nVibeedit 0.1.0 is the first release.\n", true));
        assert_eq!(without_draft("- New.\n"), ("- New.\n", false));
        assert_eq!(without_draft("<!-- DRAFT never closed"), ("", true));
        assert!(checked_notes(NOTES, without_draft("<!-- DRAFT -->\n").0, None).is_err());
    }

    /// Every interface language has notes, and they read as notes once their draft comment is gone.
    #[test]
    fn the_drafted_notes_are_notes() {
        let languages = languages(&root().join("resources")).unwrap();
        assert_eq!(languages.len(), 35);
        let files = languages.iter().map(|language| match language.as_str() {
            "en" => NOTES.to_string(),
            other => translated_notes(other),
        });
        for file in files {
            let written = files::read_to_string(root().join(&file)).unwrap();
            let (text, _) = without_draft(&written);
            let notes = checked_notes(&file, text, None).unwrap();
            assert!(!notes.contains("]]>") && !notes.contains("<!--"), "{file}");
        }
    }

    #[test]
    fn the_release_checks_every_language_strictly() {
        let command = translation_test();
        let args: Vec<_> = command.get_args().collect();
        assert_eq!(args, ["test", "--package", "xtask", "--test", "translations"]);
        let envs: Vec<_> = command.get_envs().collect();
        assert!(
            envs.contains(&("IDE_I18N_RELEASE".as_ref(), Some("1".as_ref()))),
            "{envs:?}"
        );
        assert!(envs.contains(&("IDE_I18N_LANGUAGES".as_ref(), None)), "{envs:?}");
        assert_eq!(command.get_current_dir(), Some(root().as_path()));
    }

    /// The strict check stays switched by the variable the release sets, in the test file it runs.
    #[test]
    fn the_translation_test_reads_the_release_switch() {
        let test = files::read_to_string(root().join("tests/translations.rs")).unwrap();
        assert!(test.contains("std::env::var_os(\"IDE_I18N_RELEASE\")"));
        assert!(test.contains("fn every_language_translates_every_text_for_a_release()"));
    }

    #[test]
    fn the_developer_id_is_found_among_the_identities() {
        let listed = "  1) 1111111111111111111111111111111111111111 \"Apple Development: Someone (TEAM)\"\n  \
                      2) 2222222222222222222222222222222222222222 \"Developer ID Application: Someone (TEAM)\"\n     \
                      2 valid identities found\n";
        assert_eq!(
            first_developer_id(listed),
            Some((
                "2222222222222222222222222222222222222222".to_string(),
                "Developer ID Application: Someone (TEAM)".to_string()
            ))
        );
        assert_eq!(first_developer_id("     0 valid identities found\n"), None);
    }
}
