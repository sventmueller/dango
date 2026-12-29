//! The tasks `cargo xtask` explains itself with, and the options a task takes.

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
  integration [--list] [--paid] [--only <group>[,<group>…]]
                                   the checks against real servers, CLIs and services with this Mac's sign-ins;
                                   --list only says what would run and why the rest is skipped; the groups that use
                                   paid accounts run only with --paid or when --only names them
  release [--notarize] [--layout] [--deltas]
                                   an app with dictation and a disk image each for Apple Silicon and Intel, update feed and
                                   Homebrew Cask. Without --notarize a dry run into
                                   target/release-dry-run: signed with the local certificate,
                                   nothing sent to Apple or anywhere, the version unchanged; --layout has Finder lay out the
                                   image window, which opens it on screen. With --notarize: Developer ID, notarized and
                                   stapled, into dist/; the version unchanged. --deltas adds delta updates from the
                                   last three versions, some minutes each
  block-list <source.toml>         the list of blocked connectors (E605) with its signature into target/block-list/, for
                                   publishing by hand; <source.toml> has a number, higher than every one before, and a
                                   [[blocked]] with recipe, why and, unless every version is meant, versions for each;
                                   signs with the update feed's key from the keychain
  connectors-check [--accept]      whether the services the connector recipes name are still where they were, sign users
                                   in as before and show the same actions (E605), without an account; fails naming what
                                   differs from crates/ide-connectors/recipes/seen.json, which --accept writes anew;
                                   needs the network
  mac-programs                     target/mac-programs/<target>/dist/ide with dictation for Apple Silicon and for Intel;
                                   needs rustup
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
  ci                               cargo fmt, then cargo deny's advisories, the size of the last distribution built,
                                   check with every test, compat, the Linux servers, the iPhone app's start in the simulator and every offline self-test; goes on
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
  structure [--cycles]             fail for a Rust file over 1000 lines, a model.rs or flow.rs that uses objc2 (E98,
                                   E525), modules in dependency cycles (E523), a type over 100 methods or 30 fields, a
                                   dependency no code uses, a shared crate that reaches ide-product, an app's name or an
                                   unshared crate, and any member that depends on a crate of ../tapa; --cycles prints
                                   every cycle with its edges and the places to cut instead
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
  tools                            compare the tools the app installs, pinned in crates/ide-tools, and the pinned
                                   Node.js with their projects' newest releases (R201); a line with ! is behind; needs
                                   network, gh and npm
  remote-testbed up|down           make or remove the folder remote workspaces are tested against (E218), on the machine
                                   IDE_REMOTE_TESTBED names as <host>:/opt/<name>; up changes nothing that is there
                                   already, down removes only a folder with the testbed's marker
  rules [--places|--lower]         fail for state in unlisted statics, system callbacks outside guarded, literal sizes,
                                   unseen thread failures, scenarios that end early without give_up or skip, writes past
                                   the safe writers (E527), citations in the docs that no longer hold (E342) and what
                                   else xtask/src/rules.rs lists, and for more of what it counts, such as lookups of
                                   global state and errors dropped unseen, than xtask/ceilings.toml allows, naming the
                                   files that grew since the last commit; --places prints every counted place by
                                   ceiling, file and line, --lower lowers the ceilings to the present counts and
                                   takes out the rows of thread-locals.md whose static is gone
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

/// Which of `known` the arguments name; any other argument is an error.
pub(crate) fn flags<const N: usize>(args: &[String], known: [&str; N]) -> Result<[bool; N], String> {
    if let Some(unknown) = args.iter().find(|a| !known.contains(&a.as_str())) {
        return Err(format!("unknown argument {unknown}\n{USAGE}"));
    }
    Ok(known.map(|flag| args.iter().any(|a| a == flag)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn strings(args: &[&str]) -> Vec<String> {
        args.iter().map(ToString::to_string).collect()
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
}
