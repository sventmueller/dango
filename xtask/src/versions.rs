//! The one version of the project (docs/development.md, "Builds"): `version` in `[workspace.package]` of the root
//! `Cargo.toml`, which every member inherits but the shared crates and the workspace-hack, which Tapa builds too: they
//! keep a fixed version of their own, so a release of Dango leaves Tapa's lock file alone (A5 in docs/phase-15.md).
//! `cargo xtask versions`, a step of `make lint`, fails for any place that holds another, and for a change to the
//! recorded messages of a released protocol ([`released`]); `deploy` raises the version in the manifest and in the lock
//! files and lists the protocol folder that release is the first to speak, and the seal's fingerprint leaves both out.

use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

use crate::*;

/// The manifest that holds the version.
pub(crate) const MANIFEST: &str = "Cargo.toml";

/// The lock files that list the workspace's members.
const LOCKS: [&str; 2] = ["Cargo.lock", "fuzz/Cargo.lock"];

/// Every file a release changes with its version.
pub(crate) const FILES: [&str; 4] = [MANIFEST, LOCKS[0], LOCKS[1], released::FILE];

/// What the fingerprint puts in place of the version.
const NEUTRAL: &str = "0.0.0";

const SECTION: &str = "[workspace.package]";

/// The line range of `section`'s keys in `manifest`.
fn section_lines<'a>(manifest: &'a str, section: &str) -> impl Iterator<Item = (usize, &'a str)> {
    manifest
        .lines()
        .enumerate()
        .skip_while(move |(_, line)| line.trim() != section)
        .skip(1)
        .take_while(|(_, line)| !line.trim_start().starts_with('['))
}

/// The value of a `version = "…"` line.
fn quoted_version(line: &str) -> Option<&str> {
    let value = line.strip_prefix("version")?.trim_start().strip_prefix('=')?.trim();
    value.strip_prefix('"')?.strip_suffix('"')
}

/// The version in `[workspace.package]` of `manifest`.
pub(crate) fn workspace_version(manifest: &str) -> Option<&str> {
    section_lines(manifest, SECTION).find_map(|(_, line)| quoted_version(line))
}

/// `manifest` with `version` in `[workspace.package]`.
fn with_workspace_version(manifest: &str, version: &str) -> Result<String, String> {
    let (index, _) = section_lines(manifest, SECTION)
        .find(|(_, line)| quoted_version(line).is_some())
        .ok_or_else(|| format!("{MANIFEST} has no version in {SECTION}"))?;
    let mut lines: Vec<String> = manifest.lines().map(str::to_string).collect();
    lines[index] = format!("version = \"{version}\"");
    let mut text = lines.join("\n");
    if manifest.ends_with('\n') {
        text.push('\n');
    }
    Ok(text)
}

/// One `[[package]]` entry of a lock file: its name, its version and whether it comes from a registry or git.
struct Locked<'a> {
    name: &'a str,
    version: &'a str,
    sourced: bool,
}

fn locked(block: &str) -> Option<Locked<'_>> {
    let value = |key: &str| {
        block.lines().find_map(|line| {
            let rest = line.strip_prefix(key)?.trim_start().strip_prefix('=')?.trim();
            rest.strip_prefix('"')?.strip_suffix('"')
        })
    };
    Some(Locked {
        name: value("name")?,
        version: value("version")?,
        sourced: value("source").is_some(),
    })
}

/// The lock file split before each `[[package]]`, so the parts joined again are the file.
fn blocks(lock: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = lock.match_indices("[[package]]\n").map(|(at, _)| at).collect();
    starts.insert(0, 0);
    starts.dedup();
    starts.push(lock.len());
    starts.windows(2).map(|pair| &lock[pair[0]..pair[1]]).collect()
}

/// `lock` with `version` for each of `members`.
fn lock_with(lock: &str, members: &BTreeSet<String>, version: &str) -> String {
    blocks(lock)
        .into_iter()
        .map(|block| match locked(block) {
            Some(entry) if !entry.sourced && members.contains(entry.name) => block.replacen(
                &format!("version = \"{}\"", entry.version),
                &format!("version = \"{version}\""),
                1,
            ),
            _ => block.to_string(),
        })
        .collect()
}

/// Each of `members` in `lock` with the version it is locked at.
fn locked_members<'a>(lock: &'a str, members: &BTreeSet<String>) -> Vec<(&'a str, &'a str)> {
    blocks(lock)
        .into_iter()
        .filter_map(locked)
        .filter(|entry| !entry.sourced && members.contains(entry.name))
        .map(|entry| (entry.name, entry.version))
        .collect()
}

/// `text` of the file `path` without what a release changes, for the fingerprint of a checkout that holds the files
/// `tracked`.
pub(crate) fn neutral(path: &str, text: &str, members: &BTreeSet<String>, tracked: &str) -> String {
    if path == MANIFEST {
        with_workspace_version(text, NEUTRAL).unwrap_or_else(|_| text.to_string())
    } else if path == released::FILE {
        released::neutral(text, tracked)
    } else {
        lock_with(text, members, NEUTRAL)
    }
}

/// The version of the checkout in `dir`.
pub(crate) fn read(dir: &Path) -> Result<String, String> {
    let path = dir.join(MANIFEST);
    let text = files::read_to_string(&path)?;
    match workspace_version(&text) {
        Some(version) if is_version(version) => Ok(version.to_string()),
        Some(version) => Err(format!("{}: {version:?} is not major.minor.build", path.display())),
        None => Err(format!("{}: no version in {SECTION}", path.display())),
    }
}

/// Major, minor and build number, digits only.
pub(crate) fn is_version(v: &str) -> bool {
    let parts: Vec<&str> = v.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
}

/// The current version, from `[workspace.package]` of Cargo.toml. Only deploy changes it.
pub(crate) fn version() -> Result<String, String> {
    versions::read(&root())
}

/// The version after `version`: the same major and minor, the next build number.
pub(crate) fn following(version: &str) -> Result<String, String> {
    if !is_version(version) {
        return Err(format!("{version:?} is not major.minor.build"));
    }
    let (head, build) = version.rsplit_once('.').ok_or("no build number")?;
    let build: u64 = build.parse().map_err(|e| format!("build number {build}: {e}"))?;
    let next = build.checked_add(1).ok_or("the build number is at its maximum")?;
    Ok(format!("{head}.{next}"))
}

/// The version after `version` that raises the minor number and starts the build number at 0.
pub(crate) fn following_minor(version: &str) -> Result<String, String> {
    if !is_version(version) {
        return Err(format!("{version:?} is not major.minor.build"));
    }
    let mut parts = version.split('.');
    let (major, minor) = (parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let minor: u64 = minor.parse().map_err(|e| format!("minor number {minor}: {e}"))?;
    let next = minor.checked_add(1).ok_or("the minor number is at its maximum")?;
    Ok(format!("{major}.{next}.0"))
}

/// The version after `version` that raises the major number and starts minor and build number at 0.
pub(crate) fn following_major(version: &str) -> Result<String, String> {
    if !is_version(version) {
        return Err(format!("{version:?} is not major.minor.build"));
    }
    let major = version.split('.').next().unwrap_or_default();
    let major: u64 = major.parse().map_err(|e| format!("major number {major}: {e}"))?;
    let next = major.checked_add(1).ok_or("the major number is at its maximum")?;
    Ok(format!("{next}.0.0"))
}

/// The names of the workspace's members in `dir` that carry the project's version, those with a fixed one left out;
/// none where there is no manifest.
pub(crate) fn members(sh: &mut dyn Shell, dir: &Path) -> Result<BTreeSet<String>, String> {
    if !dir.join(MANIFEST).exists() {
        return Ok(BTreeSet::new());
    }
    let metadata = metadata(sh, dir, &[])?;
    Ok(packages(&metadata)?
        .into_iter()
        .filter(|package| !package.fixed)
        .map(|package| package.name)
        .collect())
}

fn metadata(sh: &mut dyn Shell, dir: &Path, extra: &[&str]) -> Result<String, String> {
    sh.stdout(
        Command::new(env!("CARGO"))
            .current_dir(dir)
            .args(["metadata", "--no-deps", "--format-version", "1", "--offline"])
            .args(extra),
    )
}

/// What a release changes in the checkout in `dir`: lists its newest protocol folder as released, where it has any,
/// and bumps to `version`.
pub(crate) fn raise(sh: &mut dyn Shell, dir: &Path, members: &BTreeSet<String>, version: &str) -> Result<(), String> {
    if dir.join(released::FILE).exists()
        && let Some(folder) = released::freeze(sh, dir)?
    {
        println!("{version} is the first release of protocol folder {folder}, which stays as it is from now on");
    }
    bump(dir, members, version)
}

/// Writes `version` into the manifest in `dir` and into each of its lock files there is, for `members`.
pub(crate) fn bump(dir: &Path, members: &BTreeSet<String>, version: &str) -> Result<(), String> {
    let manifest = dir.join(MANIFEST);
    files::write(
        &manifest,
        with_workspace_version(&files::read_to_string(&manifest)?, version)?,
    )?;
    for lock in LOCKS {
        let path = dir.join(lock);
        if path.exists() {
            files::write(&path, lock_with(&files::read_to_string(&path)?, members, version))?;
        }
    }
    Ok(())
}

/// A workspace member as `cargo metadata` lists it.
struct Package {
    name: String,
    version: String,
    manifest: String,
    /// Whether it keeps a fixed version: a shared crate, marked `[package.metadata.shared]` (G8), or the workspace-hack.
    fixed: bool,
}

fn packages(metadata: &str) -> Result<Vec<Package>, String> {
    let metadata: Value = serde_json::from_str(metadata).map_err(|e| format!("cargo metadata: {e}"))?;
    let packages = metadata["packages"]
        .as_array()
        .ok_or("cargo metadata lists no packages")?;
    Ok(packages
        .iter()
        .map(|package| Package {
            name: package["name"].as_str().unwrap_or_default().to_string(),
            version: package["version"].as_str().unwrap_or_default().to_string(),
            manifest: package["manifest_path"].as_str().unwrap_or_default().to_string(),
            fixed: !package["metadata"]["shared"].is_null() || package["name"].as_str() == Some(crate::deps::HACK),
        })
        .collect())
}

/// Whether the `[package]` section of `manifest` names a version of its own, and whether it inherits the workspace's.
fn package_version(manifest: &str) -> (bool, bool) {
    let mut own = false;
    let mut inherited = false;
    for (_, line) in section_lines(manifest, "[package]") {
        let line = line.trim();
        if line.starts_with("version.workspace") || line.replace(' ', "").starts_with("version={workspace=true") {
            inherited = true;
        } else if quoted_version(line).is_some() {
            own = true;
        }
    }
    (own, inherited)
}

/// `cargo xtask versions`.
pub(crate) fn versions(args: &[String]) -> Result<(), String> {
    let [freeze] = flags(args, ["--freeze"])?;
    if freeze {
        released::tested(&mut System, &root())?;
        match released::freeze(&mut System, &root())? {
            Some(folder) => println!("the recorded messages in folder {folder} count as released"),
            None => println!("the newest folder of recorded messages is released already"),
        }
    }
    check()
}

fn check() -> Result<(), String> {
    let sh: &mut dyn Shell = &mut System;
    let dir = root();
    let version = read(&dir)?;
    let mut problems = Vec::new();
    if dir.join("VERSION").exists() {
        problems.push(format!("VERSION is back: the version is in {SECTION} of {MANIFEST}"));
    }
    let members = packages(&metadata(sh, &dir, &["--locked"]).map_err(|e| {
        format!("{e}\nCargo.lock does not match the manifests: run cargo metadata once and commit Cargo.lock")
    })?)?;
    let names: BTreeSet<String> = members
        .iter()
        .filter(|package| !package.fixed)
        .map(|package| package.name.clone())
        .collect();
    let mut manifests = BTreeSet::new();
    for package in &members {
        manifests.insert(crate::source::relative(&dir, Path::new(&package.manifest)));
        problems.extend(version_rule(package, &files::read_to_string(&package.manifest)?));
        if !package.fixed && package.version != version {
            problems.push(format!(
                "{} has version {}, not {version}",
                package.name, package.version
            ));
        }
    }
    for lock in LOCKS {
        let path = dir.join(lock);
        if !path.exists() {
            continue;
        }
        for (name, locked) in locked_members(&files::read_to_string(&path)?, &names) {
            if locked != version {
                problems.push(format!("{lock} locks {name} at {locked}, not {version}"));
            }
        }
    }
    problems.extend(others(sh, &dir, &manifests, &version)?);
    problems.extend(released::dropped(sh, &git::Git::at(&dir))?);
    problems.extend(released::changed(sh, &dir)?);
    if problems.is_empty() {
        println!(
            "{version} everywhere: {} members, their lock entries and the tag v{version}; {} crates Tapa builds \
             with a fixed version",
            names.len(),
            members.len() - names.len()
        );
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// What is wrong with how `package`'s `manifest` names its version: a shared crate and the workspace-hack keep a fixed
/// one, every other member inherits the workspace's.
fn version_rule(package: &Package, manifest: &str) -> Option<String> {
    let (own, inherited) = package_version(manifest);
    if package.fixed && (!own || inherited) {
        Some(format!(
            "{}: a crate Tapa builds keeps a fixed version of its own instead of version.workspace (A5)",
            package.manifest
        ))
    } else if !package.fixed && (own || !inherited) {
        Some(format!(
            "{}: set version.workspace = true instead of a version of its own",
            package.manifest
        ))
    } else {
        None
    }
}

/// What is wrong outside the members: a manifest with a version of its own, a crate that reads its own package version
/// instead of `ide_product::VERSION`, and a version without its tag.
fn others(sh: &mut dyn Shell, dir: &Path, members: &BTreeSet<String>, version: &str) -> Result<Vec<String>, String> {
    let git = |sh: &mut dyn Shell, args: &[&str]| sh.stdout(Command::new("git").arg("-C").arg(dir).args(args));
    let mut problems = Vec::new();
    for manifest in git(sh, &["ls-files", "--", "*Cargo.toml", ":!:vendor/**"])?.lines() {
        // The index still lists a manifest deleted but not yet staged as deleted.
        if members.contains(manifest) || !dir.join(manifest).exists() {
            continue;
        }
        if package_version(&files::read_to_string(dir.join(manifest))?).0 {
            problems.push(format!(
                "{manifest} names a version of its own; leave it out, since only the workspace has one"
            ));
        }
    }
    for file in git(
        sh,
        &[
            "grep",
            "-l",
            "--untracked",
            "CARGO_PKG_VERSION",
            "--",
            "src",
            "crates",
            ":!:crates/ide-product",
        ],
    )
    .unwrap_or_default()
    .lines()
    {
        problems.push(format!("{file} reads CARGO_PKG_VERSION; use ide_product::VERSION"));
    }
    if !git(sh, &["tag", "--list", "v*"])?.trim().is_empty()
        && git(sh, &["tag", "--list", &format!("v{version}")])?.trim().is_empty()
    {
        problems.push(format!(
            "{version} has no tag v{version}: only make deploy raises the version, and an interrupted one finishes or \
             undoes it when run again"
        ));
    }
    Ok(problems)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_have_three_numbers() {
        assert!(is_version("0.1.0") && is_version("12.3.456"));
        assert!(!is_version("1.0") && !is_version("1.0.x") && !is_version("1..1") && !is_version("1.0.1.2"));
        assert!(!is_version("") && !is_version("1.0.-1") && !is_version(" 1.0.1"));
    }

    #[test]
    fn a_deploy_raises_only_the_build_number() {
        assert_eq!(following("0.1.0").unwrap(), "0.1.1");
        assert_eq!(following("2.3.99").unwrap(), "2.3.100");
        assert!(following("1.0").is_err() && following("1.0.x").is_err());
        assert!(following(&format!("1.0.{}", u64::MAX)).is_err());
        assert_eq!(following_minor("0.2.9").unwrap(), "0.3.0");
        assert_eq!(following_minor("1.9.0").unwrap(), "1.10.0");
        assert!(following_minor("1.0").is_err());
        assert_eq!(following_major("0.3.4").unwrap(), "1.0.0");
        assert_eq!(following_major("1.9.12").unwrap(), "2.0.0");
        assert!(following_major("1.0").is_err());
    }

    #[test]
    fn the_version_of_the_repository_is_valid() {
        assert!(version().is_ok());
    }

    const MANIFEST_TEXT: &str = "[workspace]\nmembers = [\"crates/*\"]\n\n[workspace.package]\nversion = \"0.3.4\"\n\
                                 edition = \"2024\"\n\n[package]\nname = \"app\"\nversion.workspace = true\n";

    const LOCK: &str = "version = 4\n\n[[package]]\nname = \"app\"\nversion = \"0.3.4\"\ndependencies = [\n \"serde\",\n \
                        \"sibling\",\n]\n\n[[package]]\nname = \"serde\"\nversion = \"0.3.4\"\nsource = \
                        \"registry+https://github.com/rust-lang/crates.io-index\"\n\n[[package]]\nname = \
                        \"sibling\"\nversion = \"0.3.4\"\n";

    fn app() -> BTreeSet<String> {
        ["app".to_string()].into()
    }

    #[test]
    fn the_version_is_read_from_the_workspace_section_only() {
        assert_eq!(workspace_version(MANIFEST_TEXT), Some("0.3.4"));
        assert_eq!(workspace_version("[package]\nversion = \"1.0.0\"\n"), None);
        let raised = with_workspace_version(MANIFEST_TEXT, "0.3.5").unwrap();
        assert_eq!(raised, MANIFEST_TEXT.replace("0.3.4", "0.3.5"));
        assert!(with_workspace_version("[package]\nname = \"x\"\n", "1.0.0").is_err());
    }

    #[test]
    fn a_bump_changes_the_members_in_the_lock_and_nothing_else() {
        let raised = lock_with(LOCK, &app(), "0.3.5");
        assert_eq!(
            raised,
            LOCK.replacen(
                "name = \"app\"\nversion = \"0.3.4\"",
                "name = \"app\"\nversion = \"0.3.5\"",
                1
            )
        );
        assert_eq!(locked_members(&raised, &app()), [("app", "0.3.5")]);
        assert_eq!(blocks(LOCK).concat(), LOCK);
    }

    #[test]
    fn the_neutral_text_is_the_same_on_both_sides_of_a_bump() {
        let lock = lock_with(LOCK, &app(), "0.3.5");
        let manifest = with_workspace_version(MANIFEST_TEXT, "0.3.5").unwrap();
        assert_eq!(
            neutral("Cargo.lock", &lock, &app(), ""),
            neutral("Cargo.lock", LOCK, &app(), "")
        );
        assert_eq!(
            neutral(MANIFEST, &manifest, &app(), ""),
            neutral(MANIFEST, MANIFEST_TEXT, &app(), "")
        );
        assert_ne!(neutral(MANIFEST, MANIFEST_TEXT, &app(), ""), MANIFEST_TEXT);
    }

    #[test]
    fn a_shared_crate_keeps_a_fixed_version_and_every_other_member_inherits() {
        let package = |fixed| Package {
            name: "x".into(),
            version: "1.0.0".into(),
            manifest: "crates/x/Cargo.toml".into(),
            fixed,
        };
        let fixed = "[package]\nname = \"x\"\nversion = \"1.0.0\"\n";
        let inherited = "[package]\nname = \"x\"\nversion.workspace = true\n";
        assert_eq!(version_rule(&package(true), fixed), None);
        assert_eq!(version_rule(&package(false), inherited), None);
        assert!(version_rule(&package(true), inherited).is_some_and(|problem| problem.contains("(A5)")));
        assert!(version_rule(&package(false), fixed).is_some_and(|problem| problem.contains("version.workspace")));
    }

    #[test]
    fn the_shared_crates_and_the_hack_keep_a_fixed_version() {
        let metadata = r#"{"packages": [
            {"name": "app", "version": "0.3.4", "manifest_path": "/r/Cargo.toml", "metadata": null},
            {"name": "ide-a", "version": "1.0.0", "manifest_path": "/r/crates/ide-a/Cargo.toml",
             "metadata": {"shared": {}}},
            {"name": "ide-workspace-hack", "version": "1.0.0", "manifest_path": "/r/crates/h/Cargo.toml",
             "metadata": null}
        ]}"#;
        let packages = packages(metadata).unwrap();
        assert_eq!(
            packages.iter().map(|p| (p.name.as_str(), p.fixed)).collect::<Vec<_>>(),
            [("app", false), ("ide-a", true), ("ide-workspace-hack", true)]
        );
    }

    #[test]
    fn a_member_must_inherit_and_other_manifests_name_none() {
        assert_eq!(package_version(MANIFEST_TEXT), (false, true));
        assert_eq!(
            package_version("[package]\nname = \"x\"\nversion = { workspace = true }\n"),
            (false, true)
        );
        assert_eq!(
            package_version("[package]\nname = \"x\"\nversion = \"0.1.0\"\n"),
            (true, false)
        );
        assert_eq!(
            package_version("[package]\nname = \"x\"\n\n[dependencies]\nversion = \"1\"\n"),
            (false, false)
        );
    }
}
