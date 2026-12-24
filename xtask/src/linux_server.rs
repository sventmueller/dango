//! The Linux servers the app carries for remote hosts, so a host runs the server of exactly the app's version (E119):
//! `ide-server` static with musl for x86_64 and aarch64, built with `cargo-zigbuild` from a copy of the three
//! repositories whose workspace-hack has an empty unified section, since hakari unifies for macOS alone (E194) and its
//! features would pull AppKit into the Linux build.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::*;

/// Each processor's target and the folder the bundle carries its program in.
pub(crate) const LINUX: [(&str, &str); 2] = [
    ("x86_64-unknown-linux-musl", "x86_64"),
    ("aarch64-unknown-linux-musl", "aarch64"),
];

/// The built programs, each with the bundle's folder for it.
pub(crate) type Servers = Vec<(PathBuf, &'static str)>;

/// The repositories the build needs, by their folder beside this one; this one first.
const REPOSITORIES: [&str; 3] = ["dango", "splat", "lowspeak"];

/// The bundle's folder of the servers, under `Contents/Resources`.
pub(crate) const RESOURCES: &str = "linux";

/// The name of a carried server, as `ide-ui-remote` looks for it.
const CARRIED: &str = "ide-server.lzma";

/// How many compilers build the servers, few enough to leave the Mac build beside it most of the processor and memory.
const JOBS: &str = "3";

/// Where the copy and its build live, apart from the Mac build whose workspace-hack differs.
fn dir() -> PathBuf {
    target_dir().join("linux-server")
}

/// The program built for `target` with the copy and its build in `dir`.
fn program_in(dir: &Path, target: &str) -> PathBuf {
    dir.join("target").join(target).join("dist/ide-server")
}

/// Builds the servers for both processors and gives each with the bundle's folder for it.
pub(crate) fn build(sh: &mut dyn Shell) -> Result<Servers, String> {
    build_in(sh, &dir(), &root())
}

/// `build` with the copy and its build in `dir`, of the repository at `root` and its siblings.
fn build_in(sh: &mut dyn Shell, dir: &Path, root: &Path) -> Result<Servers, String> {
    let copy = dir.join("src");
    let root = root.to_path_buf();
    let parent = root.parent().ok_or("the repository has no parent folder")?;
    for (index, name) in REPOSITORIES.iter().enumerate() {
        let from = if index == 0 { root.clone() } else { parent.join(name) };
        let mut rsync = Command::new("rsync");
        // Hide release output on the sender so an older copy is also removed from this generated tree.
        rsync.args(["-a", "--delete", "--filter", "H /dist"]);
        for skipped in ["target", ".git", ".claude", "node_modules", "local", ".playwright-mcp"] {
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
            .env("CARGO_TARGET_DIR", dir.join("target"))
            .env("CARGO_BUILD_JOBS", JOBS)
            // No line tables: the profile's are for dsymutil, and rustc has no such tool for these targets.
            .env("CARGO_PROFILE_DIST_DEBUG", "false")
            .env("CARGO_PROFILE_DIST_SPLIT_DEBUGINFO", "off")
            // The emptied workspace-hack drops entries from the copy's lock file, so it cannot be `--locked`.
            .args([
                "zigbuild",
                "--profile",
                "dist",
                "--package",
                "ide-server",
                "--bin",
                "ide-server",
            ])
            .args(["--target", target]);
        sh.run(&mut build)
            .map_err(|error| format!("{error}; the Linux servers need `brew install zig cargo-zigbuild`"))?;
    }
    Ok(LINUX
        .iter()
        .map(|(target, arch)| (program_in(dir, target), *arch))
        .collect())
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

/// The servers `bundle` carries: built here for a build that ships, else the ones an earlier
/// `cargo xtask linux-server` left, if any.
fn servers(sh: &mut dyn Shell, bundle: Build) -> Result<Servers, String> {
    servers_in(sh, bundle, &dir())
}

fn servers_in(sh: &mut dyn Shell, bundle: Build, dir: &Path) -> Result<Servers, String> {
    match bundle {
        Build::Release | Build::Distribution(_) => build_in(sh, dir, &root()),
        Build::Debug => Ok(LINUX
            .iter()
            .map(|(target, arch)| (program_in(dir, target), *arch))
            .filter(|(program, _)| program.exists())
            .collect()),
        Build::Selftest { .. } => Ok(Vec::new()),
    }
}

/// What `mac` builds and the servers `bundle` carries, built at the same time: they share no build folder.
pub(crate) fn beside<T>(bundle: Build, mac: impl FnOnce() -> Result<T, String>) -> Result<(T, Servers), String> {
    std::thread::scope(|scope| {
        let servers = scope.spawn(|| {
            let servers = servers(&mut System, bundle);
            if let Err(error) = &servers {
                eprintln!("error: the Linux servers failed, the build stops after the Mac programs: {error}");
            }
            servers
        });
        let built = mac()?;
        let servers = servers.join().map_err(|_| "building the Linux servers panicked")??;
        Ok((built, servers))
    })
}

/// Puts `servers` packed into `resources` of the bundle: a remote host gets one of them once, every Mac carries both.
pub(crate) fn carry(servers: &Servers, resources: &Path) -> Result<(), String> {
    for (program, arch) in servers {
        let folder = resources.join(RESOURCES).join(arch);
        files::create_dir_all(&folder)?;
        let packed = program.with_file_name(CARRIED);
        if !is_current(&packed, program) {
            packing::pack_program(program, &packed)?;
        }
        files::copy(&packed, folder.join(CARRIED))?;
    }
    Ok(())
}

/// Whether `packed` is of `program` as it is now: packing takes some ten seconds, which every debug bundle would wait.
fn is_current(packed: &Path, program: &Path) -> bool {
    let changed = |path: &Path| std::fs::metadata(path).and_then(|found| found.modified()).ok();
    changed(packed)
        .zip(changed(program))
        .is_some_and(|(packed, program)| packed > program)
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
        carry(&servers(&mut sh, Build::of(true, true)).unwrap(), &resources).unwrap();
        assert!(sh.commands.is_empty(), "nothing built");
        assert!(!resources.join(RESOURCES).exists());
    }

    /// A shell whose rsync leaves the workspace-hack's manifest in the copy, whose rustup names a toolchain and whose
    /// cargo leaves each program where it builds it, or fails without zig when `zig` is false.
    fn building(dir: &Path, zig: bool) -> crate::shell::fake::Fake<impl FnMut(&Command, &str) -> (i32, String)> {
        let dir = dir.to_path_buf();
        crate::shell::fake::Fake::new(move |_: &Command, line: &str| {
            if line.starts_with("rsync") && line.ends_with("src/dango") {
                let hack = dir.join("src/dango/crates/ide-workspace-hack/Cargo.toml");
                std::fs::create_dir_all(hack.parent().unwrap()).unwrap();
                std::fs::write(hack, "a\n### BEGIN HAKARI SECTION\nobjc2 = 1\n### END HAKARI SECTION\n").unwrap();
            }
            if line.contains("which cargo") {
                return (0, "/rt/bin/cargo\n".into());
            }
            if line.contains("which rustc") {
                return (0, "/rt/bin/rustc\n".into());
            }
            if line.contains("zigbuild") {
                if !zig {
                    return (1, String::new());
                }
                let target = line.rsplit(' ').next().unwrap_or_default();
                let program = program_in(&dir, target);
                std::fs::create_dir_all(program.parent().unwrap()).unwrap();
                std::fs::write(program, target.repeat(100)).unwrap();
            }
            (0, String::new())
        })
    }

    #[test]
    fn a_release_builds_both_servers_from_a_copy_without_the_unified_section_and_carries_them() {
        let dir = crate::shell::fake::scratch("linux-server-build");
        let resources = dir.join("Resources");
        let mut sh = building(&dir, true);
        carry(&servers_in(&mut sh, Build::Release, &dir).unwrap(), &resources).unwrap();
        assert_eq!(sh.of("rsync").len(), REPOSITORIES.len());
        assert!(sh.of("rsync").iter().all(|line| line.contains("H /dist")));
        let builds = sh.of("/rt/bin/cargo");
        assert_eq!(builds.len(), LINUX.len(), "{builds:?}");
        assert!(
            builds
                .iter()
                .all(|line| line.contains("zigbuild --profile dist --package ide-server"))
        );
        let hack = std::fs::read_to_string(dir.join("src/dango/crates/ide-workspace-hack/Cargo.toml")).unwrap();
        assert!(!hack.contains("objc2"), "{hack}");
        for (target, arch) in LINUX {
            let carried = resources.join(RESOURCES).join(arch).join(CARRIED);
            assert_eq!(packing::unpack_program(&carried), target.repeat(100).into_bytes());
        }
    }

    #[test]
    fn a_debug_bundle_carries_what_an_earlier_build_left_and_builds_nothing() {
        let dir = crate::shell::fake::scratch("linux-server-debug");
        let resources = dir.join("Resources");
        let left = program_in(&dir, LINUX[1].0);
        std::fs::create_dir_all(left.parent().unwrap()).unwrap();
        std::fs::write(&left, "built".repeat(100)).unwrap();
        let mut sh = building(&dir, true);
        carry(&servers_in(&mut sh, Build::of(false, false), &dir).unwrap(), &resources).unwrap();
        assert!(sh.commands.is_empty());
        assert!(resources.join(RESOURCES).join(LINUX[1].1).join(CARRIED).exists());
        assert!(!resources.join(RESOURCES).join(LINUX[0].1).exists());
    }

    #[test]
    fn a_program_is_packed_again_only_once_it_changed() {
        let dir = crate::shell::fake::scratch("linux-server-packed");
        let program = dir.join("ide-server");
        let packed = dir.join(CARRIED);
        std::fs::write(&program, "one ".repeat(100)).unwrap();
        assert!(!is_current(&packed, &program));
        std::fs::write(&packed, "packed").unwrap();
        let written = std::fs::metadata(&program).unwrap().modified().unwrap();
        let at = |path: &Path, seconds| {
            let file = std::fs::File::options().write(true).open(path).unwrap();
            file.set_modified(written + std::time::Duration::from_secs(seconds))
                .unwrap();
        };
        at(&packed, 1);
        assert!(is_current(&packed, &program));
        at(&program, 2);
        assert!(!is_current(&packed, &program));
    }

    #[test]
    fn a_missing_zig_says_what_to_install() {
        let dir = crate::shell::fake::scratch("linux-server-no-zig");
        let failed = build_in(&mut building(&dir, false), &dir, &dir).unwrap_err();
        assert!(failed.contains("brew install zig cargo-zigbuild"), "{failed}");
    }

    #[test]
    fn the_programs_land_in_the_linux_servers_own_target_folder() {
        let program = program_in(&dir(), "x86_64-unknown-linux-musl");
        assert!(program.ends_with("linux-server/target/x86_64-unknown-linux-musl/dist/ide-server"));
    }
}
