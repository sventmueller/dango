//! Negative controls: each rule must fail and each ceiling must count more on the workspace as it is with one breach of
//! it planted in a real file. A rule whose paths or names have drifted from the code passes the code as it is while
//! seeing none of it; this is what tells the two apart.

use super::*;

/// The breaches, each a real file and the code appended to it.
const PLANTED: [(&str, &str); 7] = [
    (
        "src/host.rs",
        "/// Planted (E1).\nfn control_app() {\n    let b = RcBlock::new(|| go());\n    \
         std::thread::spawn(h);\n    let c = crate::window::shell::app();\n    let d = std::fs::read(p);\n    let g = p.is_dir();\n    \
         let e = r.recv();\n    let f = a.lock_ignoring_poison();\n    let k = NSColor::labelColor();\n}\n\
         static CONTROL_STATE: Mutex<u8> = Mutex::new(0);\nfn control_error() -> Result<(), String> { Ok(()) }\n",
    ),
    (
        "crates/ide-ui-remote/src/lib.rs",
        "fn control_copy() { std::fs::write(p, b); }\n",
    ),
    (
        "crates/ide-ui-git/src/lib.rs",
        "#[cfg(feature = \"selftest\")]\nmod selftest {}\npub mod control_undocumented {}\n\
         fn control_state() { crate::host::host().state(); }\n",
    ),
    (
        "crates/ide-session/src/handle.rs",
        "fn control_path(kind: PathKind) -> bool {\n    match kind {\n        PathKind::Codex => true,\n        \
         _ => false,\n    }\n}\n",
    ),
    (
        "crates/ide-core/src/lib.rs",
        "fn control_spawn() { let _ = std::thread::Builder::new().spawn(g); }\n\
         #[expect(clippy::unwrap_used, reason = \"control\")]\nfn control_unwraps() { a(); b(); }\n\
         fn control_unsafe() { unsafe { f() } }\nfn control_swallowed() { std::fs::read(p).unwrap_or_default(); }\n\
         fn control_branch() { if let Ok(b) = std::fs::read(p) { go(b); } }\n\
         fn control_test() -> bool { std::fs::read(p).is_ok() }\n\
         fn control_discard() { let _ = std::fs::rename(p, q); }\n\
         fn control_write() { std::fs::write(p, b); }\n\
         #[cfg(test)]\nmod control_waits {\n    fn t() { std::thread::sleep(d); }\n}\n",
    ),
    (
        "crates/ide-companion-ios/src/link.rs",
        "#[cfg(test)]\nmod control_ios {\n    #[test]\n    fn t() {}\n}\n",
    ),
    (
        "src/selftest/scenarios.rs",
        "fn control_ending() {\n    let Some(v) = open(x) else {\n        return finish(NAME);\n    };\n    \
         go(v);\n}\nfn control_pause() { std::thread::sleep(d); }\n",
    ),
];

/// What the review must say of the breaches: two parts of the same line each.
const EXPECTED: [(&str, &str); 14] = [
    ("src/host.rs:", "the body of a block"),
    ("src/host.rs:", "a thread started past"),
    ("src/host.rs:", "stays as it is under a theme"),
    ("src/host.rs:", "an error as a bare String"),
    ("src/host.rs:", "static CONTROL_STATE keeps state"),
    ("crates/ide-ui-remote/src/lib.rs:", "go through ide_mirror"),
    (
        "crates/ide-ui-git/src/lib.rs:",
        "a self-test module outside selftest_probe",
    ),
    (
        "crates/ide-ui-git/src/lib.rs:",
        "public module `control_undocumented` without a doc comment",
    ),
    (
        "crates/ide-session/src/handle.rs:",
        "a match over the agents' paths with a catch-all arm",
    ),
    ("crates/ide-core/src/lib.rs:", "the result of spawning"),
    (
        "crates/ide-core/src/lib.rs:",
        "std::fs::write in control_write writes over a file directly",
    ),
    ("crates/ide-companion-ios/src/link.rs:", "never runs"),
    ("src/selftest/scenarios.rs:", "finish after return"),
    (
        "crates/ide-core/src/lib.rs:",
        "an exception from the panic lints on a whole body",
    ),
];

/// What each ceiling counts more of with the breaches: one of its own each, but three kinds of wait on the main thread.
const COUNTED: [(&str, usize); 13] = [
    ("app_lookups", 1),
    ("state_lookups", 1),
    ("main_thread_waits", 4),
    ("selftest_pauses", 1),
    ("ignored_poison", 1),
    ("test_waits", 1),
    ("unsafe_blocks", 1),
    ("string_errors", 1),
    ("plan_numbers", 1),
    ("swallowed_errors", 1),
    ("silent_branches", 1),
    ("reasonless_tests", 1),
    ("discarded_results", 1),
];

#[test]
fn every_rule_and_ceiling_sees_a_breach_planted_in_the_real_code() {
    let root = root();
    let text = std::fs::read_to_string(root.join(INVENTORY)).unwrap();
    let ws = Workspace::load_with(&root, &FOLDERS, &PLANTED).unwrap();
    let problems = review(&ws, &inventory(&text));
    let missing: Vec<String> = EXPECTED
        .iter()
        .filter(|(a, b)| !problems.iter().any(|line| line.contains(a) && line.contains(b)))
        .map(|(a, b)| format!("{a} … {b}"))
        .collect();
    assert!(missing.is_empty(), "blind to {missing:#?} in\n{}", problems.join("\n"));
    let planted = count(&ws);
    let as_it_is = PLANTED.map(|(path, _)| {
        let text = std::fs::read_to_string(root.join(path)).unwrap();
        (path.to_string(), Some(text))
    });
    let real = count(&ws.before(&FOLDERS, as_it_is.into()).unwrap());
    let more: Vec<(&str, usize)> = planted
        .iter()
        .zip(&real)
        .map(|(planted, real)| (planted.name, planted.total() - real.total()))
        .collect();
    assert_eq!(more, COUNTED);
}
