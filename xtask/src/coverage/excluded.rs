//! The files the coverage report leaves out or counts apart.

/// A build script, a file of unit tests by cargo-llvm-cov's convention (`tests.rs`, `*_tests.rs`, `*-tests.rs`),
/// which its report leaves out, or a crate's entry points for its fuzz targets, built only with the feature `fuzzing`.
pub(super) fn is_not_counted(name: &str) -> bool {
    matches!(name, "build.rs" | "tests.rs" | "fuzzing.rs") || name.ends_with("_tests.rs") || name.ends_with("-tests.rs")
}

/// Entry points no instrumented run can record: launchd starts the services in an App Sandbox that cannot write profile
/// data, and the `preview` scenario exercises the decoding one through the app; the iPhone app's entry point only runs on
/// an iPhone, the Mac's build of it only names where it runs.
pub(super) const UNMEASURABLE: &[&str] = &[
    "src/decoder_main.rs",
    "crates/ide-companion-ios/src/main.rs",
    "crates/ide-extension-service/src/main.rs",
];

/// Code no test run can reach: `cargo xtask compare` drives other apps with the owner's screen-capture and
/// accessibility permissions, which a test run never holds, and the companion probe measures round trips through
/// iCloud to a real iPhone from a build signed for it, and a workspace switch in real full screen needs a Space and
/// the active app, which the self-test runner forbids (docs/development.md runs it by hand).
pub(super) fn is_unmeasurable(file: &str) -> bool {
    UNMEASURABLE.contains(&file)
        || file == "xtask/src/compare.rs"
        || file.starts_with("xtask/src/compare/")
        || file == "src/companion_probe.rs"
        || file == "src/window/workspaces/exchange.rs"
}

/// Modules behind `cfg(target_os = "linux")` or outside Apple's targets, which no program built for the Mac contains;
/// the Linux build of `ide-server` compiles them.
pub(super) const LINUX_ONLY: &[&str] = &[
    "crates/ide-core/src/main_lane.rs",
    "crates/ide-core/src/system/linux.rs",
    "crates/ide-leitstand/src/power/other.rs",
    "crates/ide-process/src/reaper/pidfd.rs",
    "crates/ide-process/src/sandbox/landlock.rs",
];

/// A file of the iPhone app that no program built for the Mac contains, which only an iPhone runs; the parts of the
/// crate the Mac builds and tests count as any other file (`cargo xtask companion --check` builds the rest).
pub(super) fn is_ios_only(file: &str) -> bool {
    file.starts_with("crates/ide-companion-ios/")
}

/// Code that exists only to test the rest, at `file` from the workspace root: the window self-test scenarios, their
/// probe surface and hooks, the ACP test agent with its recorder, the stand-ins of the Codex and OpenCode servers and of
/// the server's ACP agent, and the host the app's unit tests of remote workspaces share. xtask's self-test runner is
/// tooling and counts.
pub(super) fn is_test_only(file: &str) -> bool {
    file == "src/selftest.rs"
        || file.starts_with("src/selftest/")
        || file == "src/probe.rs"
        || (file.ends_with("/selftest.rs") && !file.starts_with("xtask/"))
        || file.contains("/selftest/")
        || file.ends_with("/selftest_probe.rs")
        || file.contains("/selftest_probe/")
        || file == "crates/ide-acp/src/test_agent.rs"
        || file.starts_with("crates/ide-remote-testing/")
        || file.starts_with("crates/ide-acp/src/bin/")
        || ["ide-codex", "ide-opencode"].iter().any(|c| {
            file == format!("crates/{c}/src/test_server.rs")
                || file.starts_with(&format!("crates/{c}/src/test_server/"))
        })
        || ["ide-codex", "ide-opencode", "ide-session", "ide-server"]
            .iter()
            .any(|c| file.starts_with(&format!("crates/{c}/src/bin/")))
}
