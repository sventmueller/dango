use std::os::unix::fs::PermissionsExt;
use std::process::Command;

use super::*;
use crate::testing::{Canned, THEME, folder, gzip, install_with, manifest, put, store, theme_archive, theme_package};
use ide_core::testing::{Scratch, scratch};
use ide_net::unpack::testing::{Entry, tar};

fn gallery(id: &str, version: &str) -> (Source, String) {
    let id = ExtensionId::new(id).unwrap();
    let version = Version::new(version).unwrap();
    let address = download_address(&id, &version);
    (Source::Gallery { id, version }, address)
}

/// Installs the archive `bytes` as the gallery's `dusk` 1.1.0 over an installed 1.0.0, which has to stay when it fails.
fn update_with(bytes: &[u8]) -> Error {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let old = put(&store, "dusk", "1.0.0");
    let (source, address) = gallery("dusk", "1.1.0");
    let net = Canned::default();
    net.answer(&address, bytes);
    let error = install_with(&store, &net, &source).unwrap_err();
    assert_old_stays(&root, &store, &old);
    error
}

fn assert_old_stays(root: &Scratch, store: &Store, old: &Key) {
    let installed = store.installed().unwrap();
    assert_eq!(installed.iter().map(|one| &one.key).collect::<Vec<_>>(), [old]);
    assert_eq!(installed[0].used, crate::store::Use::On);
    store.package(old).unwrap();
    assert_eq!(
        fs::read_dir(root.join("staging")).unwrap().count(),
        0,
        "nothing is left over"
    );
}

#[test]
fn a_package_of_the_gallery_is_downloaded_checked_and_chosen() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let old = put(&store, "dusk", "1.0.0");
    let (source, address) = gallery("dusk", "1.1.0");
    let net = Canned::default();
    net.answer(&address, &theme_archive("dusk", "1.1.0"));
    let mut steps = Vec::new();
    let installer = Installer {
        store: &store,
        net: &net,
        supervisor: &Supervisor::new(),
        env: &[],
    };
    let key = installer
        .install(&source, &Cancel::new(), &mut |progress| {
            if let Progress::Step(step) = progress {
                steps.push(step);
            }
        })
        .unwrap();
    assert_eq!(steps, [Step::Downloading, Step::Unpacking, Step::Verifying, Step::Done]);
    assert_ne!(key, old);
    let installed = store.installed().unwrap();
    assert_eq!((installed.len(), &installed[0].key), (1, &key));
    assert_eq!(installed[0].origin, Origin::Gallery);
    assert!(
        installed[0]
            .archive_sha256
            .as_ref()
            .is_some_and(|digest| digest.len() == 64)
    );
    assert_eq!(net.asked(), [address]);
}

#[test]
fn the_same_files_are_one_version_wherever_they_came_from() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let folder = put(&store, "dusk", "1.0.0");
    let (source, address) = gallery("dusk", "1.0.0");
    let net = Canned::default();
    net.answer(&address, &theme_archive("dusk", "1.0.0"));
    assert_eq!(install_with(&store, &net, &source).unwrap(), folder);
}

#[test]
fn a_harmful_archive_is_refused_and_the_old_version_stays() {
    let manifest = manifest("dusk", "1.1.0");
    let good = || {
        [
            Entry::File("extension.toml", manifest.as_bytes(), 0o644),
            Entry::File("themes/dusk.json", THEME.as_bytes(), 0o644),
        ]
    };
    for bad in [
        Entry::File("../../../evil", b"x", 0o644),
        Entry::File("/tmp/evil", b"x", 0o644),
        Entry::File("themes/../../evil", b"x", 0o644),
        Entry::Link("themes/door", "/etc/passwd"),
        Entry::Link("themes/near", "dusk.json"),
        Entry::Hard("themes/hard", "themes/dusk.json"),
        Entry::File("themes/dusk.json", b"again", 0o644),
    ] {
        let mut entries: Vec<Entry> = good().into();
        entries.push(bad);
        let error = update_with(&gzip(&tar(&entries)));
        assert!(matches!(error, Error::Refused(_)), "{error}");
    }
}

#[test]
fn an_archive_that_grows_past_the_limit_is_refused_before_it_is_written() {
    // The header promises more than the limit; nothing of it has to be there.
    let mut bytes = tar(&[Entry::File("huge", b"", 0o644)]);
    bytes[124..136].copy_from_slice(format!("{:011o}\0", LIMITS.bytes + 1).as_bytes());
    bytes[148..156].copy_from_slice(b"        ");
    let sum: u32 = bytes[..512].iter().map(|&b| u32::from(b)).sum();
    bytes[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    let error = update_with(&gzip(&bytes));
    assert!(
        matches!(&error, Error::Refused(why) if why.contains("bytes")),
        "{error}"
    );
}

#[test]
fn a_cut_or_damaged_archive_is_refused() {
    let whole = theme_archive("dusk", "1.1.0");
    for bytes in [
        &whole[..whole.len() / 2],
        &b"\x1f\x8bnonsense"[..],
        &b"<html>not found</html>"[..],
    ] {
        let error = update_with(bytes);
        assert!(matches!(error, Error::Refused(_)), "{error}");
    }
}

#[test]
fn another_extension_or_version_than_asked_for_is_refused() {
    for (id, version) in [("dawn", "1.1.0"), ("dusk", "9.0.0")] {
        let error = update_with(&theme_archive(id, version));
        assert!(matches!(error, Error::Mismatch { .. }), "{error}");
    }
}

#[test]
fn a_package_that_cannot_be_used_is_not_installed() {
    let manifest = manifest("dusk", "1.1.0");
    let archive = |theme: &str| {
        gzip(&tar(&[
            Entry::File("extension.toml", manifest.as_bytes(), 0o644),
            Entry::File("themes/dusk.json", theme.as_bytes(), 0o644),
        ]))
    };
    assert!(matches!(update_with(&archive("{")), Error::Unreadable(_)));
    assert!(matches!(update_with(&gzip(&tar(&[]))), Error::NotAPackage));
}

#[test]
fn a_lost_connection_and_no_connection_leave_the_old_version() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let old = put(&store, "dusk", "1.0.0");
    let (source, address) = gallery("dusk", "1.1.0");
    let net = Canned::default();
    assert!(matches!(install_with(&store, &net, &source), Err(Error::Network(_))));
    let whole = theme_archive("dusk", "1.1.0");
    net.break_after(&address, &whole[..whole.len() / 2]);
    assert!(matches!(install_with(&store, &net, &source), Err(Error::Network(_))));
    assert_old_stays(&root, &store, &old);
}

#[test]
fn a_disk_that_takes_nothing_leaves_the_old_version() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let old = put(&store, "dusk", "1.0.0");
    let package = theme_package("dusk", "1.1.0");
    let source = Source::Folder(package.to_path_buf());
    for folder in ["staging", "versions/dusk"] {
        let folder = root.join(folder);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o500)).unwrap();
        let result = install_with(&store, &Canned::default(), &source);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).unwrap();
        assert!(matches!(result, Err(Error::Io(_))), "{result:?}");
        assert_old_stays(&root, &store, &old);
    }
}

#[test]
fn a_cancelled_installation_leaves_the_old_version() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let old = put(&store, "dusk", "1.0.0");
    let package = theme_package("dusk", "1.1.0");
    let source = Source::Folder(package.to_path_buf());
    for at in [Step::Unpacking, Step::Verifying] {
        let cancel = Cancel::new();
        let installer = Installer {
            store: &store,
            net: &Canned::default(),
            supervisor: &Supervisor::new(),
            env: &[],
        };
        let result = installer.install(&source, &cancel, &mut |progress| {
            if progress == Progress::Step(at) {
                cancel.cancel();
            }
        });
        assert!(matches!(result, Err(Error::Cancelled)), "{result:?}");
        assert_old_stays(&root, &store, &old);
    }
}

#[test]
fn an_archive_may_hold_the_folder_or_its_content() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let manifest = manifest("dusk", "1.0.0");
    let archive = root.join("dusk.tar");
    let nested = tar(&[
        Entry::File("dusk-1.0.0/extension.toml", manifest.as_bytes(), 0o644),
        Entry::File("dusk-1.0.0/themes/dusk.json", THEME.as_bytes(), 0o644),
    ]);
    let source = Source::Archive(archive.clone());
    fs::write(&archive, nested).unwrap();
    let key = install_with(&store, &Canned::default(), &source).unwrap();
    fs::write(&archive, theme_archive("dusk", "1.0.0")).unwrap();
    assert_eq!(install_with(&store, &Canned::default(), &source).unwrap(), key);
    assert_eq!(store.package(&key).unwrap().themes().unwrap().items.len(), 2);
}

#[test]
fn a_folder_without_a_manifest_is_no_package() {
    let store_folder = scratch("extensions-install");
    let store = store(&store_folder, "app.one");
    let source = Source::Folder(folder(&[("readme", "x")]).to_path_buf());
    let result = install_with(&store, &Canned::default(), &source);
    assert!(matches!(result, Err(Error::NotAPackage)));
}

/// Runs git in `dir` for a test's repository; what it printed.
fn git(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("/usr/bin/git")
        .args([
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "-c",
            "commit.gpgSign=false",
        ])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

#[test]
fn a_repository_is_installed_at_its_exact_revision() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let repository = theme_package("dusk", "1.0.0");
    // An author's own folder may hold links, which are left out rather than refused.
    std::os::unix::fs::symlink("extension.toml", repository.join("door")).unwrap();
    git(&repository, &["init", "--quiet", "--initial-branch=main"]);
    git(&repository, &["add", "."]);
    git(&repository, &["commit", "--quiet", "-m", "one"]);
    git(&repository, &["tag", "v1"]);
    let first = git(&repository, &["rev-parse", "HEAD"]);
    fs::write(repository.join("extension.toml"), manifest("dusk", "2.0.0")).unwrap();
    git(&repository, &["commit", "--quiet", "-am", "two"]);
    let second = git(&repository, &["rev-parse", "HEAD"]);

    for (revision, version, commit) in [(Some("v1"), "1.0.0", first), (None, "2.0.0", second)] {
        let source = Source::Git {
            address: GitAddress::local(&repository),
            revision: revision.map(str::to_string),
        };
        let key = install_with(&store, &Canned::default(), &source).unwrap();
        assert_eq!(key.version.as_str(), version);
        let installed = store.installed().unwrap();
        assert!(matches!(&installed[0].origin, Origin::Git { revision, .. } if *revision == commit));
        let package = store.package(&key).unwrap();
        assert!(!package.root().join(".git").exists() && !package.root().join("door").exists());
    }
}

#[test]
fn a_repository_or_revision_that_is_not_there_says_what_git_said() {
    let root = scratch("extensions-install");
    let store = store(&root, "app.one");
    let source = |revision: &str| Source::Git {
        address: GitAddress::local(&root.join("nowhere")),
        revision: Some(revision.into()),
    };
    for revision in ["main", "--upload-pack=x"] {
        let result = install_with(&store, &Canned::default(), &source(revision));
        assert!(
            matches!(&result, Err(Error::Git(said)) if !said.is_empty()),
            "{result:?}"
        );
    }
}
