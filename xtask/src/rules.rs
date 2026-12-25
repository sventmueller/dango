//! The checks that keep the app's AppKit code to the rules CLAUDE.md names and the compiler cannot see: no state in
//! statics of the app or any crate that bypass the app context unless xtask/thread-locals.md lists them (E97), state
//! handed along rather than looked up (E143), no leaked objects, system callbacks inside `guarded`, sizes from
//! `style.rs`, no thread whose failure to start goes unnoticed (E142), errors the user reads in their own words (E141),
//! self-test scenarios that end early only through `give_up` or `skip`, no more calls that may wait on the main thread
//! (E197), no more fixed pauses in the self-test, no write into a remote workspace's copy past `ide-mirror` (E207), no
//! write over a file past the safe writers (E527), no more errors dropped unseen in any of four forms (E508, E530),
//! self-test hooks only in `selftest_probe` modules, a doc comment on every crate and public module, citations in the
//! docs that hold (E342), no more polls and sleeps in test code (E354), no test in a module only iOS builds (E522), no copy of a helper `ide-core` holds, no
//! catch-all over the paths of the agents' sessions (E512), comments that stand on their own (E515) and no reference to where Phase 24's ideas came from (C1 in
//! docs/phase-24.md). They read the syntax trees of
//! `crate::source`, so comments, strings, imports, renames and the `cfg` of tests and the self-test count as the
//! compiler sees them.

mod blocking;
mod callbacks;
mod citations;
mod colours;
mod comments;
#[cfg(test)]
mod controls;
mod copy_writes;
mod direct_writes;
mod disk_asks;
mod docs;
mod endings;
mod errors;
mod exceptions;
mod helpers;
mod ios_tests;
mod lookups;
mod origin;
mod paths;
mod pauses;
mod poison;
mod probes;
mod statics;
mod string_errors;
mod swallowed;
mod threads;
mod unsafe_blocks;
mod waits;

use std::collections::BTreeSet;

use crate::root;
use crate::source::{Hooks, Source, Workspace, walk};
use crate::thread_locals::{INVENTORY, Inventory, STATICS_HEADING, Static, inventory};

use swallowed::Form;

/// The self-test's own harness, which is not app state and may block, leak and wait as a test does.
const SELFTEST: &str = "src/selftest";

/// The AppKit crates split off the app (E99), which the rules cover like the app's own code. A list rather than the
/// prefix `crates/ide-ui-`, so a crate that moves in under such a name is not covered unseen (F17 in docs/phase-15.md).
const APP_UI_CRATES: [&str; 30] = [
    "ide-ui-activity",
    "ide-ui-agent",
    "ide-ui-agent-cards",
    "ide-ui-agent-composer",
    "ide-ui-agent-kit",
    "ide-ui-agent-model",
    "ide-ui-agent-own",
    "ide-ui-browser",
    "ide-ui-ci",
    "ide-ui-common",
    "ide-ui-companion",
    "ide-ui-containers",
    "ide-ui-debug",
    "ide-ui-dictation",
    "ide-ui-editor",
    "ide-ui-export",
    "ide-ui-extensions",
    "ide-ui-factory",
    "ide-ui-files",
    "ide-ui-git",
    "ide-ui-icons",
    "ide-ui-lsp",
    "ide-ui-preview",
    "ide-ui-remote",
    "ide-ui-server",
    "ide-ui-settings",
    "ide-ui-terminal",
    "ide-ui-terminal-render",
    "ide-ui-tests",
    "ide-ui-workspaces",
];

/// The folders the rule about discarded threads covers.
const WORKSPACE: [&str; 3] = ["src", "crates", "xtask"];

/// How many times the app's production code may look the app context up through `window::shell::app()`, `try_app()`,
/// `AppContext::get` or `AppContext::of_delegate`, or call a function that does, instead of being handed it or a
/// window id (E97, E143); a ratchet: lower it whenever the count drops, it never rises.
const APP_LOOKUPS: usize = 31;

/// How many times the UI crates' production code may look their state up through their host's `state()` or call a
/// function that does, instead of being handed it, a ratchet like `APP_LOOKUPS` (E143).
const STATE_LOOKUPS: usize = 254;

/// How many calls into `std::fs` the app's production code may make, which wait on the disk wherever they run, a
/// ratchet like `APP_LOOKUPS` (E197).
const FS_CALLS: usize = 37;

/// How many calls of the app's production code may ask the disk about a path on the main thread, such as whether it
/// exists, a ratchet like `APP_LOOKUPS` (E513). What is left looks into the app's bundle, its data and cache folder and
/// iCloud Drive's folder, which all lie on the startup disk.
const DISK_ASKS: usize = 5;

/// How many `.recv()` calls the app's production code may make, which wait for a channel without a limit, a ratchet
/// like `APP_LOOKUPS` (E197).
const RECV_CALLS: usize = 1;

/// How many fixed pauses (`helpers::after`, `sleep`) the self-test may make, each a duration the step is about, such
/// as a key held, and none where it could wait for a state; a ratchet like `APP_LOOKUPS`.
const SELFTEST_PAUSES: usize = 32;

/// How many calls of `lock_ignoring_poison` production code may make, each on data every step leaves whole; data kept
/// consistent across several fields takes `lock_repairing` (E336), a ratchet like `APP_LOOKUPS`.
const IGNORED_POISON: usize = 407;
/// How many `Result<_, String>` the production code of `crates/` and `src/` may name, whose error loses its cause on
/// the way up; a ratchet like `APP_LOOKUPS` (E335).
const STRING_ERRORS: usize = 43;
/// How many times the production code of `crates/` and `src/` may drop the error of a call unseen with
/// `unwrap_or_default`, `unwrap_or` or `ok`, so that a failure reads as "nothing there"; a ratchet like `APP_LOOKUPS`
/// (E508).
const SWALLOWED_ERRORS: usize = 242;
/// How many times that code may take only the `Ok` of such a call with `let .. else`, `if let`, `while let` or a
/// `match` whose other branch tells nobody; a ratchet like `APP_LOOKUPS` (E530), as are the next two.
const SILENT_BRANCHES: usize = 95;
/// How many times it may ask such a call only whether it went well, with `is_ok`, `is_err` or `is_ok_and`.
const REASONLESS_TESTS: usize = 42;
/// How many times it may throw the `Result` of such a call away with `let _ =`.
const DISCARDED_RESULTS: usize = 35;
/// How many polls (`eventually`, `eventually_ok`), `thread::sleep` calls, receives with a deadline in a loop and calls
/// of test helpers that wait test code may make, which wait for another thread some time instead of reaching the state
/// in order with `ide_core::testing`'s clock and run queue; a ratchet like `APP_LOOKUPS` (E354). One of them asks real Forgejo and Gitea servers in Docker, which report nothing by
/// themselves (`ide-ci/tests/live_gitea.rs`).
const TEST_WAITS: usize = 578;
/// How many exceptions from the panic lints production code may make on a whole function, `impl`, module or file
/// instead of on the one statement that needs it; a ratchet like `APP_LOOKUPS`.
const PANIC_EXCEPTIONS: usize = 0;
/// How many `unsafe` blocks production code may hold outside the app, its AppKit crates and the iPhone app, which bind
/// Apple's UI frameworks; a ratchet like `APP_LOOKUPS`.
const UNSAFE_BLOCKS: usize = 185;

pub(crate) fn check() -> Result<(), String> {
    let root = root();
    let text = std::fs::read_to_string(root.join(INVENTORY)).map_err(|e| format!("{INVENTORY}: {e}"))?;
    let ws = Workspace::load(&root, &WORKSPACE)?;
    let summary = review(&ws, &inventory(&text));
    let citations = citations::check(&root);
    let origin = origin::check(&root);
    let comments = comments::check(&root);
    let mut said = Vec::new();
    let mut problems = Vec::new();
    match summary {
        Ok(summary) => said.push(summary),
        Err(found) => problems.push(found),
    }
    for result in [citations, origin, comments] {
        match result {
            Ok(summary) => said.push(summary),
            Err(found) => problems.extend(found),
        }
    }
    if problems.is_empty() {
        println!("{}", said.join("; "));
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

/// What `ws` breaks of the rules, or the summary of what it keeps to.
fn review(ws: &Workspace, inventory: &Inventory) -> Result<String, String> {
    let mut problems = Vec::new();
    let mut found = BTreeSet::new();
    let mut blocking = blocking::Blocking::default();
    let mut disk_asks = Vec::new();
    let mut pauses = 0;
    let mut ignored_poison = 0;
    let test_waits = waits::count(ws);
    for source in &ws.files {
        ignored_poison += hooked(source, ws, poison::IgnoredPoison::default()).found;
        problems.extend(hooked(source, ws, threads::Discarded::default()).problems);
        problems.extend(hooked(source, ws, copy_writes::CopyWrites::default()).problems);
        if pauses::in_selftest(&source.relative) {
            pauses += hooked(source, ws, pauses::Pauses::default()).found;
        }
        problems.extend(hooked(source, ws, probes::Probes::default()).problems);
        problems.extend(hooked(source, ws, helpers::Copies::default()).problems);
        problems.extend(hooked(source, ws, paths::Paths::default()).problems);
        if keeps_no_state(&source.relative) {
            found.extend(hooked(source, ws, statics::Statics::default()).0);
        }
        if !in_app(&source.relative) {
            continue;
        }
        let callbacks = hooked(source, ws, callbacks::Callbacks::default());
        problems.extend(callbacks.problems);
        problems.extend(hooked(source, ws, errors::Errors::default()).problems);
        problems.extend(hooked(source, ws, threads::Raw::default()).problems);
        problems.extend(hooked(source, ws, colours::Named::default()).problems);
        for (kind, n) in hooked(source, ws, blocking::Blocking::default()).found {
            *blocking.found.entry(kind).or_default() += n;
        }
        disk_asks.extend(hooked(source, ws, disk_asks::DiskAsks::default()).found);
    }
    problems.extend(endings::problems(ws));
    problems.extend(direct_writes::problems(ws));
    problems.extend(unlisted(&inventory.statics, &found));
    let lookups = lookups::count(ws);
    problems.extend(ratchet(
        lookups.app_total(),
        APP_LOOKUPS,
        "APP_LOOKUPS",
        &format!("lookups of the app context ({})", split(&lookups.app)),
        "hand the context, the window controller or a window id along instead (E97, E143)",
    ));
    problems.extend(ratchet(
        lookups.state_total(),
        STATE_LOOKUPS,
        "STATE_LOOKUPS",
        &format!("lookups of a UI crate's state ({})", split(&lookups.state)),
        "hand the state or the object that holds it along instead (E143)",
    ));
    problems.extend(blocking_ratchets(&blocking, &disk_asks));
    problems.extend(waits_ratchets(pauses, ignored_poison, test_waits));
    let (errors, errors_said) = error_ratchets(ws);
    problems.extend(errors);
    let (soundness, soundness_said) = soundness_ratchets(ws);
    problems.extend(soundness);
    problems.extend(docs::undocumented(ws));
    problems.extend(ios_tests::never_run(ws));
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    Ok(format!(
        "{} Rust files: {} stateful statics, all listed in {INVENTORY}; callbacks guarded, no leaks, sizes from style.rs, no thread that may fail unseen, no scenario that ends early unseen, no catch-all over the agents' paths, no test only iOS builds, no direct write over a file; {} lookups of the app context ({}) and {} of the \
         UI crates' state ({}); {} calls into std::fs, {} questions to the disk on the main thread and {} .recv() calls; {} fixed pauses in the self-test; {} polls and sleeps in \
         test code; {errors_said}; {soundness_said}; crates and public modules documented",
        ws.files.len(),
        found.len(),
        lookups.app_total(),
        split(&lookups.app),
        lookups.state_total(),
        split(&lookups.state),
        blocking.fs(),
        disk_asks.len(),
        blocking.recv(),
        pauses,
        test_waits,
    ))
}

/// The ratchets on what may wait on the main thread.
fn blocking_ratchets(blocking: &blocking::Blocking, disk_asks: &[String]) -> impl Iterator<Item = String> {
    [
        ratchet(
            blocking.fs(),
            FS_CALLS,
            "FS_CALLS",
            "calls into std::fs",
            "read and write on a lane such as ide_core::lane::DISK and hand the answer back (E197)",
        ),
        ratchet(
            disk_asks.len(),
            DISK_ASKS,
            "DISK_ASKS",
            &format!("questions to the disk on the main thread ({})", disk_asks.join(", ")),
            "ask on a lane such as ide_core::lane::READS and hand the answer back by id, or call \
             main_guard::blocking first in a function only workers run (E513)",
        ),
        ratchet(
            blocking.recv(),
            RECV_CALLS,
            "RECV_CALLS",
            ".recv() calls",
            "take the answer in a callback or with a deadline instead of waiting for it (E197)",
        ),
    ]
    .into_iter()
    .flatten()
}

/// The ratchets on errors that lose their type and on those that vanish, and what they counted.
fn error_ratchets(ws: &Workspace) -> (Vec<String>, String) {
    let string_errors = string_errors::count(ws);
    let string_errors_total: usize = string_errors.values().sum();
    let bare = ratchet(
        string_errors_total,
        STRING_ERRORS,
        "STRING_ERRORS",
        &format!("errors as a bare String ({})", split(&string_errors)),
        "give the error a type with a variant per cause that keeps its source (E335)",
    );
    let mut problems: Vec<String> = bare.into_iter().collect();
    let mut said = vec![format!("{string_errors_total} errors as a bare String")];
    let swallowed = swallowed::find(ws);
    for (form, limit, name, what) in [
        (
            Form::Default,
            SWALLOWED_ERRORS,
            "SWALLOWED_ERRORS",
            "errors dropped unseen",
        ),
        (
            Form::Branch,
            SILENT_BRANCHES,
            "SILENT_BRANCHES",
            "branches on a failure that tell nobody",
        ),
        (
            Form::Test,
            REASONLESS_TESTS,
            "REASONLESS_TESTS",
            "questions that keep only whether a call went well",
        ),
        (
            Form::Discard,
            DISCARDED_RESULTS,
            "DISCARDED_RESULTS",
            "results thrown away",
        ),
    ] {
        let count = swallowed::count(&swallowed, form);
        let total: usize = count.values().sum();
        problems.extend(ratchet(
            total,
            limit,
            name,
            &format!("{what} ({})", split(&count)),
            "match on the error: show the user that it could not be read, log it with inspect_err(..) where a default is \
             harmless, and let only NotFound mean that there is nothing (E508); cargo xtask rules --swallowed lists them",
        ));
        said.push(format!("{total} {what}"));
    }
    (problems, said.join("; "))
}

/// Prints every dropped error the ratchets of `error_ratchets` count, by form, file and line.
pub(crate) fn print_swallowed() -> Result<(), String> {
    let mut places = swallowed::find(&Workspace::load(&root(), &WORKSPACE)?);
    places.sort_by(|a, b| (a.form, &a.file, a.line).cmp(&(b.form, &b.file, b.line)));
    for place in places {
        println!("{:?} {}:{}", place.form, place.file, place.line);
    }
    Ok(())
}

/// The ratchets on exceptions from the panic lints that cover whole bodies and on `unsafe` blocks outside the UI
/// binding, and what they counted.
fn soundness_ratchets(ws: &Workspace) -> (Vec<String>, String) {
    let mut exceptions = 0;
    let mut unsafe_blocks = std::collections::BTreeMap::new();
    for source in &ws.files {
        exceptions += hooked(source, ws, exceptions::Exceptions::default()).found;
        for (owner, n) in hooked(source, ws, unsafe_blocks::UnsafeBlocks::default()).found {
            *unsafe_blocks.entry(owner).or_default() += n;
        }
    }
    let unsafe_total: usize = unsafe_blocks.values().sum();
    let problems = [
        ratchet(
            exceptions,
            PANIC_EXCEPTIONS,
            "PANIC_EXCEPTIONS",
            "exceptions from the panic lints on a whole body",
            "put the expect on the statement that unwraps or panics, so it covers that statement alone",
        ),
        ratchet(
            unsafe_total,
            UNSAFE_BLOCKS,
            "UNSAFE_BLOCKS",
            &format!("unsafe blocks outside the UI binding ({})", split(&unsafe_blocks)),
            "reach the system through a safe wrapper that already exists, such as one in ide-core",
        ),
    ]
    .into_iter()
    .flatten()
    .collect();
    let said = format!(
        "{exceptions} exceptions from the panic lints on whole bodies; {unsafe_total} unsafe blocks outside the UI \
         binding"
    );
    (problems, said)
}

/// The ratchets on the self-test's pauses, the locks that ignore poison and the waits of test code.
fn waits_ratchets(pauses: usize, ignored_poison: usize, test_waits: usize) -> impl Iterator<Item = String> {
    [
        ratchet(
            pauses,
            SELFTEST_PAUSES,
            "SELFTEST_PAUSES",
            "fixed pauses in the self-test",
            "wait for the state the step needs with wait_until, wait_for, wait_drawn or next_turn, or check a \
             non-event with stays",
        ),
        ratchet(
            ignored_poison,
            IGNORED_POISON,
            "IGNORED_POISON",
            "calls of lock_ignoring_poison",
            "take lock_repairing with a repair that restores the data's consistency after a panic (E336)",
        ),
        ratchet(
            test_waits,
            TEST_WAITS,
            "TEST_WAITS",
            "polls and sleeps in test code",
            "drive the time and the order of the work with ide_core::testing::Deterministic, or wait on a channel \
             or barrier for the event itself",
        ),
    ]
    .into_iter()
    .flatten()
}

fn hooked<H: Hooks>(source: &Source, ws: &Workspace, mut hooks: H) -> H {
    walk(source, Some(&ws.index), &mut hooks);
    hooks
}

/// The counts of `kinds` as `name n`, joined.
fn split(kinds: &std::collections::BTreeMap<String, usize>) -> String {
    let parts: Vec<String> = kinds.iter().map(|(kind, n)| format!("{kind} {n}")).collect();
    if parts.is_empty() {
        "none".to_string()
    } else {
        parts.join(", ")
    }
}

/// A ratchet held to `limit` exactly: more is a regression, fewer must lower the constant `name` to the count.
fn ratchet(count: usize, limit: usize, name: &str, what: &str, instead: &str) -> Option<String> {
    match count.cmp(&limit) {
        std::cmp::Ordering::Greater => Some(format!("{count} {what}, at most {limit}: {instead}")),
        std::cmp::Ordering::Less => Some(format!(
            "{count} {what}, fewer than {limit}: lower {name} in xtask/src/rules.rs to {count}, so the count cannot \
             rise again"
        )),
        std::cmp::Ordering::Equal => None,
    }
}

/// Whether the file at `relative` belongs to the app's AppKit code that the rules cover.
fn in_app(relative: &str) -> bool {
    let app = relative.starts_with("src/")
        && !relative.starts_with(&format!("{SELFTEST}/"))
        && relative != format!("{SELFTEST}.rs");
    app || in_app_ui_crate(relative)
}

/// Whether the file at `relative` is code of the app or of a crate, whose stateful statics need a reason in the
/// inventory; xtask's own tooling is left to itself.
fn keeps_no_state(relative: &str) -> bool {
    relative.starts_with("src/") || relative.starts_with("crates/")
}

/// Whether the file at `relative` lies in one of `APP_UI_CRATES`.
fn in_app_ui_crate(relative: &str) -> bool {
    let Some(rest) = relative.strip_prefix("crates/") else {
        return false;
    };
    APP_UI_CRATES
        .iter()
        .any(|name| rest.strip_prefix(name).is_some_and(|rest| rest.starts_with('/')))
}

/// What is wrong between the statics `allowed` to keep state and those `found`.
fn unlisted(allowed: &BTreeSet<Static>, found: &BTreeSet<Static>) -> Vec<String> {
    let new = found.difference(allowed).map(|(file, name)| {
        format!(
            "{file}: static {name} keeps state outside the app context (src/context.rs) and is not listed under \
             \"{STATICS_HEADING}\" in {INVENTORY}"
        )
    });
    let gone = allowed
        .difference(found)
        .map(|(file, name)| format!("{INVENTORY}: {file} {name} is listed under \"{STATICS_HEADING}\" but is gone"));
    new.chain(gone).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    #[test]
    fn a_ratchet_fails_both_ways_with_the_value_to_put_in() {
        assert_eq!(ratchet(5, 5, "X", "lookups", "pass it"), None);
        assert_eq!(
            ratchet(6, 5, "X", "lookups", "pass it").unwrap(),
            "6 lookups, at most 5: pass it"
        );
        let lower = ratchet(4, 5, "X", "lookups", "pass it").unwrap();
        assert!(lower.contains("lower X in xtask/src/rules.rs to 4"), "{lower}");
    }

    #[test]
    fn every_rule_and_every_ratchet_take_part_in_the_review() {
        let ws = snippets(&[
            ("src/main.rs", "mod context;\nmod a;\nmod b;\n"),
            ("src/context.rs", "pub fn app() -> Rc<AppContext> { todo() }\n"),
            (
                "src/a.rs",
                "static S: Mutex<u8> = Mutex::new(0);\nfn f() {\n    std::mem::forget(x);\n    let b = \
                 RcBlock::new(|| go());\n    let _ = Builder::new().spawn(g);\n    std::thread::spawn(h);\n    \
                 let c = crate::window::shell::app();\n}\nfn e() -> Result<(), String> { Ok(()) }\n\
                 #[cfg(feature = \"selftest\")]\nmod selftest {}\n#[cfg(test)]\nmod tests {\n    fn t() { \
                 std::thread::sleep(d); }\n}\n",
            ),
            (
                "src/b.rs",
                "fn now_ms() -> u64 {\n    0\n}\nfn g() { p.exists(); }\nfn h() { let _ = std::fs::write(p, b); }\n\
                 fn i() { if let Ok(b) = std::fs::read_link(p) { go(b); } }\n\
                 fn j() -> bool { std::fs::read_link(p).is_ok() }\n",
            ),
            (
                "crates/ide-ui-export/src/lib.rs",
                "#[cfg(target_os = \"ios\")]\nmod a {\n    #[test]\n    fn t() {}\n}\n",
            ),
        ]);
        let problems = review(&ws, &Inventory::default()).unwrap_err();
        for expected in [
            "src/a.rs:3: mem::forget",
            "src/a.rs:4: the body of a block",
            "src/a.rs:5: the result of spawning",
            "src/a.rs:6: a thread started past",
            "src/a.rs:9: an error as a bare String",
            "src/a.rs: static S keeps state",
            "1 lookups of the app context (app 1), fewer than",
            "0 lookups of a UI crate's state (none), fewer than",
            "3 calls into std::fs, fewer than",
            "1 questions to the disk on the main thread (src/b.rs:4: exists), fewer than",
            "0 .recv() calls, fewer than",
            "0 calls of lock_ignoring_poison, fewer than",
            "1 polls and sleeps in test code, fewer than",
            "1 errors as a bare String (src 1), fewer than",
            "0 errors dropped unseen (none), fewer than",
            "1 branches on a failure that tell nobody (src 1), fewer than",
            "1 questions that keep only whether a call went well (src 1), fewer than",
            "1 results thrown away (src 1), fewer than",
            "src/b.rs:5: std::fs::write in h writes over a file directly",
            "src/a.rs:11: a self-test module outside selftest_probe",
            "src/b.rs:1: fn now_ms copies the helper",
            "crates/ide-ui-export/src/lib.rs: the crate root has no //!",
            "crates/ide-ui-export/src/lib.rs:4: the test t never runs",
        ] {
            assert!(problems.contains(expected), "{expected} missing in\n{problems}");
        }
    }

    #[test]
    fn a_stateful_static_counts_in_every_crate_but_not_in_xtask() {
        let code = "static S: Mutex<u8> = Mutex::new(0);\n";
        let ws = snippets(&[
            ("crates/ide-core/src/lib.rs", code),
            ("crates/ide-ui-git/src/lib.rs", code),
            ("src/main.rs", code),
            ("xtask/src/main.rs", code),
        ]);
        let problems = review(&ws, &Inventory::default()).unwrap_err();
        for file in [
            "crates/ide-core/src/lib.rs",
            "crates/ide-ui-git/src/lib.rs",
            "src/main.rs",
        ] {
            assert!(
                problems.contains(&format!("{file}: static S keeps state")),
                "{file} missing in\n{problems}"
            );
        }
        assert!(!problems.contains("xtask/src/main.rs: static S"), "{problems}");
        let listed = "## Statics\n\n| File | Static | Holds | Reason |\n|---|---|---|---|\n\
                      | `crates/ide-core/src/lib.rs` | `S` | a lock | serial |\n";
        let problems = review(&ws, &inventory(listed)).unwrap_err();
        assert!(!problems.contains("crates/ide-core/src/lib.rs: static S"), "{problems}");
    }

    #[test]
    fn the_harness_of_the_self_test_is_left_to_itself() {
        assert!(in_app("src/window/mod.rs") && in_app("crates/ide-ui-git/src/panel.rs"));
        assert!(!in_app("src/selftest.rs") && !in_app("src/selftest/probe.rs") && !in_app("crates/ide-git/src/lib.rs"));
    }

    #[test]
    fn only_the_listed_ui_crates_count_as_app_code() {
        assert!(in_app("crates/ide-ui-common/src/style.rs") && in_app("crates/ide-ui-lsp/src/lib.rs"));
        assert!(in_app("crates/ide-ui-terminal/src/lib.rs") && !in_app("crates/ide-terminal/src/lib.rs"));
        assert!(!in_app("crates/ide-ui-gitx/src/lib.rs"));
        for name in APP_UI_CRATES {
            assert!(
                root().join("crates").join(name).join("Cargo.toml").is_file(),
                "{name} is gone"
            );
        }
        let unlisted: Vec<String> = std::fs::read_dir(root().join("crates"))
            .unwrap()
            .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
            .filter(|name| name.starts_with("ide-ui-") && !APP_UI_CRATES.contains(&name.as_str()))
            .collect();
        assert!(
            unlisted.is_empty(),
            "add {unlisted:?} to APP_UI_CRATES, or the rules do not see it"
        );
    }

    #[test]
    fn the_app_code_as_it_is_passes() {
        check().unwrap();
    }
}
