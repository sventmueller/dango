use std::io::{self, Write};
use std::os::unix::fs::PermissionsExt;

use flate2::Compression;
use flate2::write::GzEncoder;
use sha2::{Digest, Sha256};

use super::*;
use crate::Download;
use crate::unpack::testing::{Entry, tar};

struct Served(Vec<u8>);

impl Net for Served {
    fn get(&self, _: &str, _: &str) -> io::Result<Download> {
        Ok(Download {
            length: Some(self.0.len() as u64),
            body: Box::new(io::Cursor::new(self.0.clone())),
        })
    }
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// A release served as `bytes`, with their digest unless `digest` names another.
fn release(bytes: &[u8], digest: Option<&str>) -> Release {
    Release {
        version: VERSION.into(),
        arch: "arm64".into(),
        url: "https://example.invalid/node.tar.gz".into(),
        sha256: digest.map_or_else(|| sha256(bytes), str::to_string),
    }
}

fn node_script(version: &str) -> String {
    format!("#!/bin/sh\necho {version}\n")
}

/// The archive of a release whose node prints `version`.
fn archive(version: &str) -> Vec<u8> {
    let top = format!("node-{VERSION}-darwin-arm64");
    let script = node_script(version);
    let node = format!("{top}/bin/node");
    let npm_cli = format!("{top}/lib/node_modules/npm/bin/npm-cli.js");
    let npm = format!("{top}/bin/npm");
    gzip(&tar(&[
        Entry::Dir(&top),
        Entry::File(&node, script.as_bytes(), 0o755),
        Entry::File(&npm_cli, b"// npm", 0o755),
        Entry::Link(&npm, "../lib/node_modules/npm/bin/npm-cli.js"),
    ]))
}

fn env_with(path: &Path) -> Vec<(String, String)> {
    vec![("PATH".into(), format!("{}:/usr/bin:/bin", path.display()))]
}

/// A folder holding a stand-in node printing `version`, for the PATH.
fn path_with_node(dir: &Path, version: &str) -> PathBuf {
    let bin = dir.join("path");
    fs::create_dir_all(&bin).unwrap();
    let node = bin.join("node");
    fs::write(&node, node_script(version)).unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

/// Puts a stand-in of the pinned release into `tools` as if it was downloaded.
fn downloaded(tools: &Path) {
    let bin = folder(tools).join("bin");
    fs::create_dir_all(&bin).unwrap();
    let node = bin.join("node");
    fs::write(&node, node_script(VERSION)).unwrap();
    fs::set_permissions(&node, fs::Permissions::from_mode(0o755)).unwrap();
    fs::write(bin.join("npm"), "").unwrap();
}

fn left_over(tools: &Path) -> Vec<String> {
    fs::read_dir(tools)
        .map(|dir| {
            dir.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_release_matching_its_digest_is_unpacked_checked_and_moved_into_place() {
    let dir = ide_core::testing::scratch("node-install");
    let tools = dir.join("tools");
    let bytes = archive(VERSION);
    let resolver = Resolver::new(&Supervisor::new(), tools.clone());
    let mut steps = Vec::new();
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let node = resolver
        .install(
            &release(&bytes, None),
            &env,
            &Served(bytes.clone()),
            &Cancel::new(),
            &mut |p| {
                if let Progress::Step(step) = p {
                    steps.push(step);
                }
            },
        )
        .unwrap();
    assert_eq!(steps, [Step::Downloading, Step::Verifying, Step::Unpacking, Step::Done]);
    assert_eq!(node.node, folder(&tools).join("bin/node"));
    assert_eq!(node.origin, Origin::Downloaded);
    assert_eq!(node.npm, Some(folder(&tools).join("bin/npm")));
    assert_eq!(fs::read(folder(&tools).join("bin/npm")).unwrap(), b"// npm");
    assert_eq!(
        left_over(&tools),
        [format!("node-{VERSION}")],
        "no scratch stays behind"
    );
    let path = tool::var(&node.env(&env), "PATH").unwrap().to_string();
    assert_eq!(path, format!("{}:/usr/bin:/bin", folder(&tools).join("bin").display()));
}

#[test]
fn a_download_with_the_wrong_digest_is_thrown_away_before_unpacking() {
    let dir = ide_core::testing::scratch("node-digest");
    let tools = dir.join("tools");
    let bytes = archive(VERSION);
    let resolver = Resolver::new(&Supervisor::new(), tools.clone());
    let mut steps = Vec::new();
    let result = resolver.install(
        &release(&bytes, Some(&"0".repeat(64))),
        &[],
        &Served(bytes),
        &Cancel::new(),
        &mut |p| {
            if let Progress::Step(step) = p {
                steps.push(step);
            }
        },
    );
    assert!(matches!(result, Err(InstallError::Checksum { .. })), "{result:?}");
    assert_eq!(steps, [Step::Downloading, Step::Verifying]);
    assert!(left_over(&tools).is_empty(), "{:?}", left_over(&tools));
}

#[test]
fn an_archive_leaving_its_folder_is_refused_and_nothing_is_installed() {
    let dir = ide_core::testing::scratch("node-escape");
    let tools = dir.join("tools");
    let top = format!("node-{VERSION}-darwin-arm64");
    let escaping = format!("{top}/../../escaped");
    let link = format!("{top}/bin/npm");
    for entries in [
        vec![Entry::File(&escaping, b"x", 0o644)],
        vec![Entry::Link(&link, "../../../etc/passwd")],
    ] {
        let bytes = gzip(&tar(&entries));
        let resolver = Resolver::new(&Supervisor::new(), tools.clone());
        let result = resolver.install(&release(&bytes, None), &[], &Served(bytes), &Cancel::new(), &mut |_| {});
        assert!(
            matches!(result, Err(InstallError::Unusable(ref why)) if why.contains("refused")),
            "{result:?}"
        );
        assert!(left_over(&tools).is_empty(), "{:?}", left_over(&tools));
        assert!(!dir.join("escaped").exists());
    }
}

#[test]
fn a_release_whose_node_reports_another_version_is_not_installed() {
    let dir = ide_core::testing::scratch("node-version");
    let tools = dir.join("tools");
    let bytes = archive("v1.0.0");
    let resolver = Resolver::new(&Supervisor::new(), tools.clone());
    let env = vec![("PATH".to_string(), "/usr/bin:/bin".to_string())];
    let result = resolver.install(
        &release(&bytes, None),
        &env,
        &Served(bytes),
        &Cancel::new(),
        &mut |_| {},
    );
    assert!(
        matches!(result, Err(InstallError::Unusable(ref why)) if why.contains("v1.0.0")),
        "{result:?}"
    );
    assert!(left_over(&tools).is_empty());
}

#[test]
fn a_compatible_node_on_the_path_wins_over_the_downloaded_one() {
    let dir = ide_core::testing::scratch("node-resolve");
    let tools = dir.join("tools");
    let resolver = Resolver::new(&Supervisor::new(), tools.clone());
    let new = path_with_node(&dir.join("new"), "v22.11.0");
    let old = path_with_node(&dir.join("old"), "v18.20.4");
    assert_eq!(resolver.find(&env_with(&old)), None, "too old and nothing downloaded");
    assert_eq!(resolver.find(&[]), None);
    let found = resolver.find(&env_with(&new)).unwrap();
    assert_eq!((found.node, found.origin), (new.join("node"), Origin::LoginShell));

    downloaded(&tools);
    let ours = folder(&tools).join("bin/node");
    let found = resolver.find(&env_with(&new)).unwrap();
    assert_eq!(found.origin, Origin::LoginShell, "the login shell's node goes first");
    assert_eq!(resolver.env(&env_with(&new)), env_with(&new));
    for env in [env_with(&old), Vec::new()] {
        let found = resolver.find(&env).unwrap();
        assert_eq!((found.node, found.origin), (ours.clone(), Origin::Downloaded));
    }
    let env = resolver.env(&env_with(&old));
    assert!(
        tool::var(&env, "PATH")
            .unwrap()
            .starts_with(&folder(&tools).join("bin").display().to_string())
    );
}

#[test]
fn a_node_that_gave_no_answer_once_is_asked_again() {
    let dir = ide_core::testing::scratch("node-asked-again");
    let resolver = Resolver::new(&Supervisor::new(), dir.join("tools"));
    let path = path_with_node(&dir.join("busy"), "v22.11.0");
    let asked = dir.join("asked");
    let script = format!(
        "#!/bin/sh\n[ -e '{0}' ] || {{ touch '{0}'; exit 1; }}\necho v22.11.0\n",
        asked.display()
    );
    fs::write(path.join("node"), script).unwrap();
    assert_eq!(resolver.find(&env_with(&path)), None);
    let found = resolver.find(&env_with(&path)).unwrap();
    assert_eq!(found.node, path.join("node"));
}

#[test]
fn the_pinned_release_has_a_digest_for_each_mac() {
    for arch in ["arm64", "x64"] {
        let release = Release::pinned(arch).unwrap();
        assert_eq!(
            release.url,
            format!("https://nodejs.org/dist/{VERSION}/node-{VERSION}-darwin-{arch}.tar.gz")
        );
        assert_eq!(release.sha256.len(), 64);
        assert!(release.sha256.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')));
    }
    assert!(matches!(Release::pinned("sparc"), Err(InstallError::Network(_))));
    assert_eq!(major_of("v22.11.0\n"), Some(22));
    assert_eq!(major_of("22"), None);
    assert!(major_of(VERSION).is_some_and(|major| major >= MIN_MAJOR));
}

#[test]
fn each_installation_gets_a_scratch_folder_of_its_own() {
    let tools = ide_core::testing::scratch("node-scratch");
    let first = own_folder(&tools).unwrap();
    let second = own_folder(&tools).unwrap();
    assert_ne!(first, second);
    assert!(first.is_dir() && second.is_dir());
}

#[test]
fn a_failed_move_puts_the_previous_install_back() {
    let dir = ide_core::testing::scratch("node-swap");
    let target = dir.join("node");
    fs::create_dir_all(target.join("bin")).unwrap();
    fs::write(target.join("bin/node"), "old").unwrap();
    let missing = dir.join("never-unpacked");
    assert!(swap_in(&missing, &target, &dir.join("aside")).is_err());
    assert_eq!(fs::read(target.join("bin/node")).unwrap(), b"old");
    let new = dir.join("new");
    fs::create_dir_all(new.join("bin")).unwrap();
    fs::write(new.join("bin/node"), "new").unwrap();
    swap_in(&new, &target, &dir.join("aside")).unwrap();
    assert_eq!(fs::read(target.join("bin/node")).unwrap(), b"new");
    assert_eq!(fs::read(dir.join("aside/bin/node")).unwrap(), b"old");
}

#[test]
fn an_installation_that_does_not_come_back_is_named_beside_the_first_failure() {
    let dir = ide_core::testing::scratch("node-swap");
    fs::create_dir(dir.join("node")).unwrap();
    // The path leads through the folder that is moved, so nothing gets back to it afterwards.
    let target = dir.join("node/../node");
    let refused = swap_in(&dir.join("missing"), &target, &dir.join("previous")).unwrap_err();
    assert!(refused.to_string().contains("could not be put back"), "{refused}");
    assert!(dir.join("previous").is_dir());

    fs::rename(dir.join("previous"), dir.join("node")).unwrap();
    swap_in(&dir.join("missing"), &dir.join("node"), &dir.join("previous")).unwrap_err();
    assert!(dir.join("node").is_dir(), "a failed swap leaves the earlier one");
}

#[test]
fn an_installation_waits_for_one_that_runs_and_a_cancel_ends_the_wait() {
    let tools = ide_core::testing::scratch("node-turn");
    let resolver = Resolver::new(&Supervisor::new(), tools.to_path_buf());
    let running = resolver.turn(&Cancel::new()).unwrap();
    let cancel = Cancel::new();
    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| resolver.turn(&cancel).map(drop));
        cancel.cancel();
        assert!(matches!(waiting.join().unwrap(), Err(InstallError::Cancelled)));
    });
    drop(running);
    assert!(resolver.turn(&Cancel::new()).is_ok());
}
