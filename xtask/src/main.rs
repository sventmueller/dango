//! Build tasks in the language of the project: the app bundle, its signature, the selftest and the release with its
//! disk image, update feed and Homebrew Cask. The Makefile names the entry points.

// Only `compare`, `displays` and `packing` reach into macOS through FFI; they allow unsafe code module by module.
#![deny(unsafe_code)]

mod affected;
mod baseline;
mod bundle;
mod cask;
mod ci;
mod claude_latest;
mod companion;
mod compare;
mod compat;
mod coverage;
mod delta;
mod deploy;
mod deps;
mod detached;
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "CoreGraphics' virtual displays and display configuration")]
mod displays;
mod focus_guard;
mod fuzz;
mod ghostty_vt;
mod homebrew_tap;
mod icloud;
mod icon;
mod integration;
#[cfg(target_os = "macos")]
#[expect(unsafe_code, reason = "a signal handler")]
mod interrupt;
mod job_build;
mod licenses;
mod linux_server;
mod notary;
#[expect(
    unsafe_code,
    reason = "Apple's Compression framework, which packs the renderer's scripts"
)]
mod packing;
mod perf;
mod phone_first;
mod release;
mod released;
mod remote_testbed;
mod rules;
mod seal;
mod seed;
mod selftest;
mod shape;
mod shared;
mod shell;
mod size;
mod source;
mod structure;
mod sweep;
mod thread_locals;
mod time_limit;
mod toolchain;
mod universal;
mod updates;
mod versions;

use std::path::PathBuf;
use std::process::{Command, ExitCode};

pub(crate) use bundle::*;
pub(crate) use icon::*;
pub(crate) use licenses::*;
pub(crate) use selftest::*;
pub(crate) use shell::{Shell, System};
pub(crate) use universal::*;

/// The package that builds the app.
pub(crate) const PACKAGE: &str = "ide-app";

/// The program the package builds, which the bundle carries under the product's name.
pub(crate) const PROGRAM: &str = "ide";

pub(crate) const USAGE: &str = "usage: cargo xtask <task>
  bundle [--release] [--selftest] [--icloud | --icloud-production]
                                   build and sign target/<profile>/<name>.app without changing the version; --icloud
                                   signs the debug app for CloudKit development, --icloud-production for the release's CloudKit database
  run [--release] [--icloud | --icloud-production]  bundle, then open the app
  selftest [--release] [<scenario>…|--offline] [--except <scenario>]…
                                   bundle the debug app, with --release the release, with the selftest built in (and
                                   dictation for its scenario); timed budgets hold only in the release; then
                                   run each scenario (probe if none, every one without network, account or person with
                                   --offline, none named after --except); compares the pictures that have accepted ones
                                   in tests/snapshots
  selftest-accept <scenario> [<picture>…]
                                   take the pictures of the last run of <scenario> as its accepted ones (all it already
                                   has if none are named)
  perf-clear                       empty target/perf/, where make perf and the perf self-tests write their measurements
  perf-compare                     compare the measurements in target/perf/ with xtask/perf/baseline.json: fail for one more
                                   than 20 % worse than its baseline, report only for one without a baseline or when
                                   the baseline is of another Mac model (sysctl hw.model)
  perf-accept                      take the measurements in target/perf/ as xtask/perf/baseline.json for this Mac model
  size [--if-built] [--app <bundle>] [--dsyms <folder>]
                                   measure the distribution bundle (target/distribution) and the code of each crate
                                   from its dSYMs' relocation maps (target/universal, or a release's dSYM folder) into
                                   target/size/size.json and compare it with xtask/perf/size.json: fail for a part of the
                                   bundle more than 3 % or a crate more than 100 KB larger; a release only warns,
                                   ci fails; --if-built does nothing without a bundle
  size-accept                      take target/size/size.json as xtask/perf/size.json
  integration [--list] [--paid] [--only <group>[,<group>…]]
                                   the checks against real servers, CLIs and services with this Mac's sign-ins;
                                   --list only says what would run and why the rest is skipped; the groups that use
                                   paid accounts run only with --paid or when --only names them
  release [--notarize] [--layout] [--deltas]
                                   the universal app with dictation, disk image, update feed and Homebrew Cask. Without
                                   --notarize a dry run into target/release-dry-run: signed with the local certificate,
                                   nothing sent to Apple or anywhere, the version unchanged; --layout has Finder lay out the
                                   image window, which opens it on screen. With --notarize: Developer ID, notarized and
                                   stapled, into dist/; the version unchanged. --deltas adds delta updates from the
                                   last three versions, some minutes each
  universal                        target/universal/ide with dictation for Apple Silicon and Intel; needs rustup
  linux-server                     the static ide-server for Linux x86_64 and aarch64 that the app installs on remote
                                   hosts; a release carries it, a debug bundle the last one built; needs rustup, zig and
                                   cargo-zigbuild
  acknowledgements                 target/Acknowledgements.txt, the license texts the distribution carries
  companion [--check] [--starts] [--demo] [--device] [--testflight] [--screenshot] [--show] [--open <workspace>[/<session>]] [-- <app arguments>]
                                   build the iPhone companion app for the simulator into target/companion/, install
                                   and start it on a booted iPhone simulator (booting one if none is); --screenshot
                                   saves its screen to target/companion/screen.png, --show opens the Simulator window,
                                   --open starts on a workspace's sessions or on one session, -- passes the rest to
                                   the app (such as -rows or -stale with --demo); --check only runs
                                   clippy on it for the simulator, --starts only checks that it keeps running there, --demo shows sample data instead of iCloud's, --device installs and starts it on the first
                                   paired iPhone, --testflight signs it for the App Store and uploads it to TestFlight
  claude-latest [--signed-in]      install the newest Claude CLI into target/claude-latest and check the contract the
                                   app relies on without a sign-in; --signed-in adds a short turn with haiku (R7)
  fuzz [<target>…|properties]      run the crates' fuzz targets (all if none) for FUZZ_SECONDS each, 60 by default, with
                                   the pinned nightly; needs rustup and cargo-fuzz. properties (also part of all) runs
                                   the property tests with PROPTEST_CASES cases, 10000 by default, and a fresh seed
                                   it prints, or PROPTEST_RNG_SEED, and the tests of the order of work with that seed
                                   and SCHEDULE_ITERATIONS seeds, 100 by default (E354)
  ghostty-vt                       build the pinned libghostty-vt into ~/.cache/ghostty-vt for ide-terminal-fuzz's
                                   comparison of ide-vt with Ghostty, which is skipped without it; needs zig, git and
                                   network
  coverage [--check] [--strict]    line coverage of cargo test and the offline selftest scenarios, instrumented with
                                   rustup's toolchain and cargo-llvm-cov, into target/coverage/, with cargo test
                                   alone and the self-test alone beside it per crate, folder and file; --check fails below
                                   90 % in total or 50 % in any file, or when cargo test alone covers the app crate other
                                   than its floor; --strict when a test or scenario failed
  ci                               cargo fmt, then cargo deny's advisories, check with every test, compat, the Linux
                                   servers, the iPhone app's start in the simulator and every offline self-test; goes on
                                   after a failure, skips what passed before for the same content, and seals the working
                                   tree's content in the local ref refs/ci-seals/<green|red>/<fp>; a locked screen leaves
                                   only the self-tests out, and nothing is sealed then
  seal fingerprint [--head]        the fingerprint of the working tree's content (or HEAD's): its git tree without
                                   the version in Cargo.toml and the lock files, with the commits and changes of
                                   ../splat and ../lowspeak
  seal explain                     the seals of HEAD's content here and on origin, and the paths that separate it from
                                   the nearest green seal
  deploy [--minor|--major] [--iphone-installed] [--background]
                                   on clean main with clean, pushed siblings: notarize the next version (with --minor
                                   the next minor version, with --major the next major version, the lower numbers 0),
                                   commit the version in Cargo.toml and
                                   the lock files,
                                   upload the draft, push main, its green seal if any and the version tag, then publish
                                   the release and put its Cask into ../homebrew-tap; --background runs it apart from the terminal and
                                   the session, with the time before each line in target/deploy.log and a notification
                                   when it ends or says nothing for 20 minutes; a release the last one's iPhone app
                                   cannot talk to needs its own app on TestFlight and --iphone-installed (R173)
  tap                              put the published Cask of the version in Cargo.toml into ../homebrew-tap after brew
                                   style, commit and push it
  thread-locals                    fail for a thread-local that xtask/thread-locals.md does not allow to stay
  versions [--freeze]              fail unless every member inherits the version of [workspace.package] but the shared
                                   crates and the workspace-hack, which keep a fixed one (A5), the lock files lock them
                                   at it, no other manifest or crate names one of its own and its tag exists; also fail when
                                   a recorded message of a released protocol changed (E484); --freeze adds the newest
                                   folder of them to the released ones, as deploy does with the version, once their
                                   tests and compat went well
  toolchain                        fail when rustc is not the version rust-toolchain.toml pins or a package's
                                   rust-version is not its minor version
  structure                        fail for a Rust file over 1000 lines or a model.rs that uses objc2 (E98), a type
                                   over 100 methods or 30 fields or a dependency no code uses past their ratchets,
                                   a shared crate that reaches ide-product, an app's name or an unshared crate, and
                                   any member that depends on a crate of ../tapa
  sweep [--dry-run]                remove from the build folders cargo's build-dir shares between all workspaces what no
                                   build read lately: every unit of a worktree that is gone, a unit its workspace's
                                   builds have not read for 7 days, every unit of a workspace unread for 30 days, then
                                   the least recently read beyond 80 GB, but none read in the last 2 days; skips a folder
                                   a build holds. make check runs it first
  test-affected [--all]            cargo test for the workspace crates changed since the upstream branch, or since HEAD
                                   without one, untracked files and uncommitted changes of the sibling repositories
                                   included, and for every crate that depends on them; the whole workspace after a
                                   change to Cargo.toml, Cargo.lock, the toolchain or .cargo/, or with --all. make check
                                   runs it, ending it after 15 min with the tests that had not finished (E353)
  limited-test <cargo test args>…  cargo test with the arguments and the same limit; make perf runs its tests so
  seed <worktree>|--hook           clone the dependencies this checkout built into the build folder of one of its
                                   worktrees, which then builds only its own crates; the post-checkout hook in
                                   xtask/hooks runs it for git worktree add, Claude Code's PreToolUse hook with --hook
                                   once per worktree, which it reads from the hook's input
  remote-testbed up|down           make or remove the folder remote workspaces are tested against (E218), on the machine
                                   IDE_REMOTE_TESTBED names as <host>:/opt/<name>; up changes nothing that is there
                                   already, down removes only a folder with the testbed's marker
  rules                            fail for unlisted stateful statics, mem::forget, unguarded blocks, literal sizes,
                                   unseen thread failures, errors as String, and lookups of global state, calls into
                                   std::fs and .recv() calls past their ratchets in the app's AppKit code, for a
                                   discarded spawn anywhere, for a self-test scenario that ends early without give_up
                                   or skip, and for a citation in the docs whose file or symbol is gone (E342)
  compat [<tag>]                   this build's server and client against those of a release, both ways, as they are and
                                   with each optional name and each method taken away once; the newest release and the
                                   oldest one of the last 12 months unless <tag> names a revision, and this build itself
                                   while none speaks protocol 6; then the handover with the last release before it; in scratch folders, without the network
  compare [--apps dango,zed|--app <app>] [--only <phase>,…] [--runs N] [--cold N] [--out <dir>] [--debug-frames]
          [--check]
                                   how fast the installed apps answer input, measured from outside: key to screen,
                                   smooth scroll, tab switch (N samples each, 30 by default) and cold start (5); each
                                   app runs as an instance of its own with a scratch home; writes report.md and
                                   results.json into target/compare. The phases are typing-rust, typing-markdown,
                                   scroll, tabs and cold; --debug-frames saves each phase's first frames before and
                                   after its input to target/compare/debug. Takes over keyboard, pointer and screen
                                   for 10 to 15 minutes; --check only checks permissions and apps
  icon                             compile assets/AppIcon.icon into assets/Assets.car and assets/AppIcon.icns; needs
                                   Xcode";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = task(&args);
    // Notify a local cache manager without making the build depend on it.
    if matches!(
        args.first().map(String::as_str),
        Some("coverage" | "deploy" | "release" | "ci" | "dmg" | "appstore")
    ) && let Some(home) = std::env::home_dir()
        && home.join(".cargo/svenos/cargo_build_gc.py").is_file()
    {
        let _ = std::fs::File::create(home.join("Library/Caches/svenos-cargo/request"));
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn task(args: &[String]) -> Result<(), String> {
    let (task, rest) = args.split_first().ok_or(USAGE)?;
    match task.as_str() {
        "bundle" => {
            let [release, selftest, cloud, production] =
                flags(rest, ["--release", "--selftest", "--icloud", "--icloud-production"])?;
            let app = icloud_or(release, selftest, cloud, production)?;
            println!("{}", app.display());
            Ok(())
        }
        "run" => {
            let [release, cloud, production] = flags(rest, ["--release", "--icloud", "--icloud-production"])?;
            let app = icloud_or(release, false, cloud, production)?;
            println!("{}", app.display());
            run(Command::new("open").arg("-n").arg(&app))
        }
        "selftest" => selftest_task(rest),
        "selftest-accept" => match rest.split_first() {
            Some((scenario, pictures)) if is_scenario(scenario) && pictures.iter().all(|p| is_scenario(p)) => {
                baseline::accept(scenario, pictures)
            }
            _ => Err(format!("selftest-accept needs a scenario and picture names\n{USAGE}")),
        },
        "perf-clear" | "perf-compare" | "perf-accept" => {
            flags(rest, [])?;
            match task.as_str() {
                "perf-clear" => perf::clear(),
                "perf-compare" => perf::compare(),
                _ => perf::accept(),
            }
        }
        "size" => size::size(rest),
        "size-accept" => {
            flags(rest, [])?;
            size::accept()
        }
        "integration" => integration::integration(rest),
        "companion" => companion::companion(rest),
        "claude-latest" => claude_latest::claude_latest(rest),
        "compare" => compare::compare(rest).map_err(|e| {
            if e.starts_with("unknown argument") {
                format!("{e}\n{USAGE}")
            } else {
                e
            }
        }),
        "fuzz" => fuzz::fuzz(rest),
        "ghostty-vt" => ghostty_vt::build(rest),
        "coverage" => coverage::coverage(rest),
        "ci" => ci::ci(rest),
        "seal" => seal::seal(rest),
        "deploy" => deploy::deploy(rest),
        "compat" => compat::compat(rest),
        "tap" => homebrew_tap::main(),
        "release" => {
            let [notarize, layout, deltas] = flags(rest, ["--notarize", "--layout", "--deltas"])?;
            let out = release::release(release::Options {
                notarize,
                layout: layout || notarize,
                deltas: if deltas { delta::SOURCES } else { 0 },
            })?;
            println!("{}", out.display());
            Ok(())
        }
        "universal" => {
            flags(rest, [])?;
            for program in universal_programs(&mut System, &[PROGRAM], &Build::Distribution.features())? {
                println!("{}", program.display());
            }
            Ok(())
        }
        "linux-server" => flags(rest, []).and_then(|_| linux_server::announce(&mut System)),
        "acknowledgements" => {
            flags(rest, [])?;
            let file = target_dir().join(ACKNOWLEDGEMENTS);
            files::write(&file, acknowledgements(&Build::Distribution.features(), None)?)?;
            println!("{}", file.display());
            Ok(())
        }
        "icon" => {
            flags(rest, [])?;
            compile_icon()
        }
        "thread-locals" | "structure" | "rules" | "toolchain" => {
            flags(rest, [])?;
            match task.as_str() {
                "thread-locals" => thread_locals::check(),
                "structure" => structure::check(),
                "rules" => rules::check(),
                _ => toolchain::check(),
            }
        }
        "versions" => versions::versions(rest),
        "sweep" => sweep::sweep(rest),
        "test-affected" => affected::test_affected(rest),
        "limited-test" => time_limit::limited_test(rest),
        "seed" => seed::seed(rest),
        "remote-testbed" => remote_testbed::remote_testbed(rest),
        _ => Err(USAGE.into()),
    }
}

/// The bundle of `bundle` and `run`: the debug app signed for iCloud with `--icloud`, else the usual one.
fn icloud_or(release: bool, selftest: bool, cloud: bool, production: bool) -> Result<PathBuf, String> {
    if cloud && production {
        return Err(format!("choose one CloudKit environment\n{USAGE}"));
    }
    match (cloud || production, release || selftest) {
        (true, true) => Err(format!("the CloudKit options sign only the debug app\n{USAGE}")),
        (true, false) => icloud::bundle(production),
        (false, _) => bundle(Build::of(release, selftest)),
    }
}

/// Which of `known` the arguments name; any other argument is an error.
pub(crate) fn flags<const N: usize>(args: &[String], known: [&str; N]) -> Result<[bool; N], String> {
    if let Some(unknown) = args.iter().find(|a| !known.contains(&a.as_str())) {
        return Err(format!("unknown argument {unknown}\n{USAGE}"));
    }
    Ok(known.map(|flag| args.iter().any(|a| a == flag)))
}

/// `cargo xtask selftest`: the debug app unless `--release` is among `args`.
fn selftest_task(args: &[String]) -> Result<(), String> {
    let release = args.iter().any(|arg| arg == "--release");
    let names: Vec<String> = args.iter().filter(|arg| *arg != "--release").cloned().collect();
    selftest(&scenarios(&names)?, release)
}

/// The scenarios the arguments name, or the default one.
pub(crate) fn scenarios(args: &[String]) -> Result<Vec<String>, String> {
    if let Some(odd) = args.iter().find(|a| !is_scenario(a) && *a != OFFLINE && *a != EXCEPT) {
        return Err(format!("{odd:?} is no scenario name\n{USAGE}"));
    }
    if args.is_empty() {
        Ok(vec![DEFAULT_SCENARIO.to_string()])
    } else {
        Ok(args.to_vec())
    }
}

pub(crate) fn root() -> PathBuf {
    // `cargo run` sets the variable for the run as well; the compiled-in path is wrong for a binary built in another
    // checkout whose target folder was copied here.
    let manifest =
        std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")), PathBuf::from);
    #[expect(clippy::expect_used, reason = "xtask is a member one level below the workspace root")]
    let workspace = manifest.parent().expect("xtask lives in the workspace");
    workspace.to_path_buf()
}

/// Where cargo builds: `CARGO_TARGET_DIR` if set, else `target/`.
pub(crate) fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR").map_or_else(|| root().join("target"), |dir| root().join(dir))
}

pub(crate) fn run(cmd: &mut Command) -> Result<(), String> {
    System.run(cmd)
}

pub(crate) fn stdout(cmd: &mut Command) -> Result<String, String> {
    System.stdout(cmd)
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

/// `std::fs` with the path in every error.
pub(crate) mod files {
    use std::fs;
    use std::path::Path;

    fn at<T>(path: &Path, result: std::io::Result<T>) -> Result<T, String> {
        result.map_err(|e| format!("{}: {e}", path.display()))
    }

    pub(crate) fn write(path: impl AsRef<Path>, content: impl AsRef<[u8]>) -> Result<(), String> {
        at(path.as_ref(), fs::write(path.as_ref(), content))
    }

    pub(crate) fn read(path: impl AsRef<Path>) -> Result<Vec<u8>, String> {
        at(path.as_ref(), fs::read(path.as_ref()))
    }

    pub(crate) fn read_to_string(path: impl AsRef<Path>) -> Result<String, String> {
        at(path.as_ref(), fs::read_to_string(path.as_ref()))
    }

    pub(crate) fn read_dir(path: impl AsRef<Path>) -> Result<fs::ReadDir, String> {
        at(path.as_ref(), fs::read_dir(path.as_ref()))
    }

    pub(crate) fn create_dir_all(path: impl AsRef<Path>) -> Result<(), String> {
        at(path.as_ref(), fs::create_dir_all(path.as_ref()))
    }

    pub(crate) fn remove_dir_all(path: impl AsRef<Path>) -> Result<(), String> {
        at(path.as_ref(), fs::remove_dir_all(path.as_ref()))
    }

    pub(crate) fn remove_file(path: impl AsRef<Path>) -> Result<(), String> {
        at(path.as_ref(), fs::remove_file(path.as_ref()))
    }

    pub(crate) fn rename(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<(), String> {
        at(from.as_ref(), fs::rename(from.as_ref(), to.as_ref()))
    }

    pub(crate) fn copy(from: impl AsRef<Path>, to: impl AsRef<Path>) -> Result<u64, String> {
        at(from.as_ref(), fs::copy(from.as_ref(), to.as_ref()))
    }

    /// A folder only its owner can enter.
    pub(crate) fn create_private_dir(path: impl AsRef<Path>) -> Result<(), String> {
        let mut builder = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        at(path.as_ref(), builder.create(path.as_ref()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(ToString::to_string).collect()
    }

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

    #[test]
    fn a_task_takes_only_the_options_it_knows() {
        assert_eq!(flags(&[], ["--release", "--selftest"]).unwrap(), [false, false]);
        assert_eq!(
            flags(&strings(&["--selftest"]), ["--release", "--selftest"]).unwrap(),
            [false, true]
        );
        assert_eq!(flags(&strings(&["--release"]), ["--release"]).unwrap(), [true]);
        assert!(flags(&strings(&["--selftest"]), ["--release"]).is_err());
        assert!(flags(&strings(&["--relase"]), ["--release"]).is_err());
    }

    #[test]
    fn a_task_with_an_option_it_does_not_know_does_nothing_but_explain() {
        assert_eq!(task(&[]).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["no-such-task"])).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["seal"])).unwrap_err(), USAGE);
        assert_eq!(task(&strings(&["seal", "mint"])).unwrap_err(), USAGE);
        for args in [
            &["bundle", "--fast"][..],
            &["run", "--selftest"],
            &["claude-latest", "--paid"],
            &["coverage", "--html"],
            &["ci", "--fast"],
            &["deploy", "--force"],
            &["seal", "fingerprint", "--tree"],
            &["seal", "explain", "x"],
            &["release", "--upload"],
            &["universal", "--release"],
            &["acknowledgements", "x"],
            &["linux-server", "x"],
            &["icon", "x"],
            &["thread-locals", "x"],
            &["structure", "x"],
            &["rules", "x"],
            &["versions", "--thaw"],
            &["sweep", "--force"],
        ] {
            let refused = task(&strings(args)).unwrap_err();
            assert!(refused.starts_with("unknown argument "), "{args:?}: {refused}");
            assert!(refused.ends_with(USAGE), "{args:?}");
        }
        assert!(
            task(&strings(&["selftest", "../escape"]))
                .unwrap_err()
                .contains("is no scenario name")
        );
        assert!(task(&strings(&["integration", "--only"])).is_err());
        assert!(
            task(&strings(&["fuzz", "no-such-target"]))
                .unwrap_err()
                .contains("no fuzz target")
        );
        assert_eq!(task(&strings(&["thread-locals"])), Ok(()));
    }

    #[test]
    fn the_selftest_runs_the_probe_unless_told_otherwise() {
        assert_eq!(scenarios(&[]).unwrap(), ["probe"]);
        assert_eq!(
            scenarios(&strings(&["probe", "editor-typing"])).unwrap(),
            ["probe", "editor-typing"]
        );
        assert!(scenarios(&strings(&["--release"])).is_err());
        assert_eq!(scenarios(&strings(&[OFFLINE])).unwrap(), [OFFLINE]);
        assert_eq!(
            scenarios(&strings(&[OFFLINE, EXCEPT, "probe"])).unwrap(),
            [OFFLINE, EXCEPT, "probe"]
        );
        assert!(scenarios(&strings(&["../escape"])).is_err());
    }
}
