//! The Linux servers the app carries for remote hosts (E119): `ide-server` static with musl for x86_64 and aarch64,
//! built with `cargo-zigbuild` from a copy of the three repositories whose workspace-hack has an empty unified section,
//! since hakari unifies for macOS alone (E194) and its features would pull AppKit into the Linux build.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::*;

/// Each processor's target and the folder the bundle carries its program in.
pub(crate) const LINUX: [(&str, &str); 2] = [
    ("x86_64-unknown-linux-musl", "x86_64"),
    ("aarch64-unknown-linux-musl", "aarch64"),
];

/// The repositories the build needs, by their folder beside this one; this one first.
const REPOSITORIES: [&str; 3] = ["dango", "splat", "lowspeak"];

/// The bundle's folder of the servers, under `Contents/Resources`.
pub(crate) const RESOURCES: &str = "linux";

/// Where the copy and its build live, apart from the Mac build whose workspace-hack differs.
fn dir() -> PathBuf {
    target_dir().join("linux-server")
}

/// The program built for `target`.
pub(crate) fn program(target: &str) -> PathBuf {
    dir().join("target").join(target).join("release/ide-server")
}

/// Builds the servers for both processors and gives each with the bundle's folder for it.
pub(crate) fn build(sh: &mut dyn Shell) -> Result<Vec<(PathBuf, &'static str)>, String> {
    let copy = dir().join("src");
    let root = root();
    let parent = root.parent().ok_or("the repository has no parent folder")?;
    for (index, name) in REPOSITORIES.iter().enumerate() {
        let from = if index == 0 { root.clone() } else { parent.join(name) };
        let mut rsync = Command::new("rsync");
        rsync.args(["-a", "--delete"]);
        for skipped in ["target", ".git", ".claude", "node_modules", "local"] {
            rsync.args(["--exclude", &format!("/{skipped}")]);
        }
        sh.run(rsync.arg(format!("{}/", from.display())).arg(copy.join(name)))?;
    }
    let hack = copy.join("dango/crates/ide-workspace-hack/Cargo.toml");
    let text = std::fs::read_to_string(&hack).map_err(|error| format!("{}: {error}", hack.display()))?;
    files::write(&hack, without_unified(&text))?;
    let cargo = rustup_cargo(sh)?;
    let bin = Path::new(cargo.get_program())
        .parent()
        .ok_or("rustup named no cargo")?
        .to_path_buf();
    for (target, _) in LINUX {
        let mut build = rustup_cargo(sh)?;
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![bin.clone()];
        paths.extend(std::env::split_paths(&path));
        build
            .current_dir(copy.join("dango"))
            .env("PATH", std::env::join_paths(paths).map_err(|error| error.to_string())?)
            .env("CARGO_TARGET_DIR", dir().join("target"))
            // The emptied workspace-hack drops entries from the copy's lock file, so it cannot be `--locked`.
            .args([
                "zigbuild",
                "--release",
                "--package",
                "ide-server",
                "--bin",
                "ide-server",
            ])
            .args(["--target", target]);
        sh.run(&mut build)
            .map_err(|error| format!("{error}; the Linux servers need `brew install zig cargo-zigbuild`"))?;
    }
    Ok(LINUX.iter().map(|(target, arch)| (program(target), *arch)).collect())
}

/// `cargo xtask linux-server`: builds the servers and prints where they are.
pub(crate) fn announce(sh: &mut dyn Shell) -> Result<(), String> {
    for (program, _) in build(sh)? {
        println!("{}", program.display());
    }
    Ok(())
}

/// The workspace-hack's manifest `text` with the lines between hakari's markers removed.
fn without_unified(text: &str) -> String {
    let mut kept = String::new();
    let mut inside = false;
    for line in text.lines() {
        if line.starts_with("### END HAKARI SECTION") {
            inside = false;
        }
        if !inside {
            kept.push_str(line);
            kept.push('\n');
        }
        if line.starts_with("### BEGIN HAKARI SECTION") {
            inside = true;
        }
    }
    kept
}

/// Puts the servers into `resources` of the bundle: built here for a build that ships, else the ones an earlier
/// `cargo xtask linux-server` left, if any.
pub(crate) fn carry(sh: &mut dyn Shell, bundle: Build, resources: &Path) -> Result<(), String> {
    let built = match bundle {
        Build::Release | Build::Distribution => build(sh)?,
        Build::Debug => LINUX
            .iter()
            .map(|(target, arch)| (program(target), *arch))
            .filter(|(program, _)| program.exists())
            .collect(),
        Build::Selftest { .. } => Vec::new(),
    };
    for (program, arch) in built {
        let folder = resources.join(RESOURCES).join(arch);
        files::create_dir_all(&folder)?;
        files::copy(&program, folder.join("ide-server"))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_unified_section_is_emptied_and_the_rest_kept() {
        let manifest = "[package]\nname = \"hack\"\n\n### BEGIN HAKARI SECTION\n[dependencies]\nobjc2 = \"1\"\n\
                        ### END HAKARI SECTION\n";
        assert_eq!(
            without_unified(manifest),
            "[package]\nname = \"hack\"\n\n### BEGIN HAKARI SECTION\n### END HAKARI SECTION\n"
        );
        assert_eq!(without_unified("a\nb\n"), "a\nb\n");
    }

    #[test]
    fn a_self_test_bundle_carries_no_server() {
        let resources = crate::shell::fake::scratch("linux-server-carry");
        let mut sh = crate::shell::fake::Fake::new(|_: &Command, _: &str| (1, String::new()));
        carry(&mut sh, Build::of(true, true), &resources).unwrap();
        assert!(sh.commands.is_empty(), "nothing built");
        assert!(!resources.join(RESOURCES).exists());
    }

    #[test]
    fn the_programs_land_in_the_linux_servers_own_target_folder() {
        let program = program("x86_64-unknown-linux-musl");
        assert!(program.ends_with("linux-server/target/x86_64-unknown-linux-musl/release/ide-server"));
    }
}
