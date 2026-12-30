//! The checks that keep the app's AppKit code to the rules CLAUDE.md names and the compiler cannot see: no state in
//! statics of the app or any crate that bypass the app context unless xtask/thread-locals.md lists them (E97), system
//! callbacks inside `guarded`, sizes from `style.rs`, no thread whose failure to start goes unnoticed (E142), errors the
//! user reads in their own words (E141), self-test scenarios that end early only through `give_up` or `skip`, no write
//! into a remote workspace's copy past `ide-mirror` (E207), no write over a file past the safe writers (E527), self-test
//! hooks only in `selftest_probe` modules, a doc comment on every crate and public module, citations in the docs that
//! hold (E342), no test in a module only iOS builds (E522), no copy of a helper `ide-core` holds, no catch-all over the
//! paths of the agents' sessions (E512), no exception from the panic lints on a whole body, comments that stand on their
//! own (E515) and no reference to where Phase 24's ideas came from (C1 in docs/phase-24.md).
//!
//! What the code still has too much of is under a ceiling (`count`, `crate::ceilings`): state looked up rather than
//! handed along (E143), waits on the main thread (E197, E513), errors dropped unseen (E508, E530) or without a type
//! (E335), locks that ignore poison (E336), polls and sleeps in test code (E354), fixed pauses in the self-test, `unsafe`
//! outside the UI binding and plan numbers outside a module's docs.
//!
//! All read the syntax trees of `crate::source`, so comments, strings, imports, renames and the `cfg` of tests and the
//! self-test count as the compiler sees them. A ban on a call that holds everywhere is no rule here but an entry of
//! `disallowed-methods` in `.clippy.toml`.

mod blocking;
mod callbacks;
mod citations;
mod colours;
mod comments;
#[cfg(test)]
mod controls;
mod copy_writes;
mod direct_writes;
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

use crate::ceilings::{self, Ceilings, Count, Places};
use crate::source::{Hooks, Source, Workspace, walk};
use crate::thread_locals::{INVENTORY, Inventory, STATICS_HEADING, Static, inventory, thread_locals, without_gone};
use crate::{committed, files, root};

use swallowed::Form;

/// The self-test's own harness, which is not app state and may block, leak and wait as a test does.
const SELFTEST: &str = "src/selftest";

/// The AppKit crates split off the app, which the rules cover like the app's own code. A list rather than the prefix
/// `crates/ide-ui-`, so a crate that moves in under such a name is not covered unseen.
const APP_UI_CRATES: [&str; 38] = [
    "ide-mac-control-app",
    "ide-mac-helper",
    "ide-mac-sources-app",
    "ide-ui-activity",
    "ide-ui-agent",
    "ide-ui-agent-cards",
    "ide-ui-agent-composer",
    "ide-ui-agent-kit",
    "ide-ui-agent-model",
    "ide-ui-agent-own",
    "ide-ui-automation",
    "ide-ui-browser",
    "ide-ui-central",
    "ide-ui-ci",
    "ide-ui-common",
    "ide-ui-companion",
    "ide-ui-connectors",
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
    "ide-ui-mac-control",
    "ide-ui-mac-sources",
    "ide-ui-preview",
    "ide-ui-remote",
    "ide-ui-server",
    "ide-ui-settings",
    "ide-ui-terminal",
    "ide-ui-terminal-render",
    "ide-ui-tests",
    "ide-ui-workspaces",
];

/// The folders whose Rust files the rules read.
const FOLDERS: [&str; 3] = ["src", "crates", "xtask"];

pub(crate) fn check() -> Result<(), String> {
    let root = root();
    let allowed = inventory(&files::read_to_string(root.join(INVENTORY))?);
    let ceilings = Ceilings::parse(&files::read_to_string(root.join(ceilings::FILE))?)?;
    // A committed file this build cannot read has no limits to compare with.
    let before = committed::text(&root, ceilings::FILE)?.and_then(|text| Ceilings::parse(&text).ok());
    let ws = Workspace::load(&root, &FOLDERS)?;
    let mut said = vec![format!("{} Rust files keep the rules", ws.files.len())];
    let mut problems = review(&ws, &allowed);
    for result in [citations::check(&root), origin::check(&root)] {
        match result {
            Ok(summary) => said.push(summary),
            Err(found) => problems.extend(found),
        }
    }
    let counts = count(&ws);
    problems.extend(ceilings.problems(&counts, before.as_ref()));
    problems.extend(ceilings.exceeded(&counts, || {
        let changed = committed::changed(&root)?;
        if changed.is_empty() {
            return Err("nothing changed since the last commit".to_string());
        }
        Ok(count(&ws.before(&FOLDERS, changed)?))
    }));
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let held: Vec<String> = counts.iter().map(|c| format!("{} {}", c.name, c.total())).collect();
    said.push(format!("under their ceilings {}", held.join(", ")));
    said.extend(ceilings.spare(&counts));
    println!("{}", said.join("; "));
    Ok(())
}

/// Lowers the ceilings to what the code holds now, and takes what is gone off the inventory of statics and the stale
/// citations.
pub(crate) fn lower() -> Result<(), String> {
    let root = root();
    let file = root.join(ceilings::FILE);
    let mut ceilings = Ceilings::parse(&files::read_to_string(&file)?)?;
    let ws = Workspace::load(&root, &FOLDERS)?;
    let mut said = ceilings.lower(&count(&ws));
    if !said.is_empty() {
        files::write(&file, ceilings.text())?;
    }
    let listed = files::read_to_string(root.join(INVENTORY))?;
    let left = without_gone(&listed, &thread_locals(&ws), &stateful(&ws));
    let gone = listed.lines().count() - left.lines().count();
    if gone > 0 {
        files::write(root.join(INVENTORY), left)?;
        said.push(format!("{gone} rows off {INVENTORY}"));
    }
    let held = citations::drop_held(&root)?;
    if held > 0 {
        said.push(format!("{held} entries off the stale citations"));
    }
    if said.is_empty() {
        said.push("no ceiling is above its count".to_string());
    }
    println!("{}", said.join("\n"));
    Ok(())
}

/// Prints every place the ceilings count, by ceiling, file and line.
pub(crate) fn print_places() -> Result<(), String> {
    for count in count(&Workspace::load(&root(), &FOLDERS)?) {
        for (file, lines) in &count.places {
            for line in lines {
                println!("{} {file}:{line}", count.name);
            }
        }
    }
    Ok(())
}

/// What `ws` breaks of the rules that allow no exception but a listed one.
fn review(ws: &Workspace, inventory: &Inventory) -> Vec<String> {
    let mut problems = Vec::new();
    for source in &ws.files {
        problems.extend(hooked::<threads::Discarded>(source, ws).problems);
        problems.extend(hooked::<copy_writes::CopyWrites>(source, ws).problems);
        problems.extend(hooked::<probes::Probes>(source, ws).problems);
        problems.extend(hooked::<helpers::Copies>(source, ws).problems);
        problems.extend(hooked::<paths::Paths>(source, ws).problems);
        problems.extend(hooked::<exceptions::Exceptions>(source, ws).problems);
        if in_app(&source.relative) {
            problems.extend(callbacks::problems(source, ws));
            problems.extend(hooked::<errors::Errors>(source, ws).problems);
            problems.extend(hooked::<threads::Raw>(source, ws).problems);
            problems.extend(hooked::<colours::Named>(source, ws).problems);
        }
    }
    problems.extend(endings::problems(ws));
    problems.extend(direct_writes::problems(ws));
    problems.extend(unlisted(&inventory.statics, &stateful(ws)));
    problems.extend(docs::undocumented(ws));
    problems.extend(ios_tests::never_run(ws));
    problems.extend(comments::leaning(ws));
    problems
}

/// What `ws` holds of each kind the ceilings limit.
fn count(ws: &Workspace) -> Vec<Count> {
    let lookups = lookups::count(ws);
    let mut counts = vec![
        Count {
            name: "app_lookups",
            what: "lookups of the app context",
            instead: "hand the context, the window controller or a window id along instead (E97, E143)",
            places: lookups.app,
        },
        Count {
            name: "state_lookups",
            what: "lookups of a UI crate's state",
            instead: "hand the state or the object that holds it along instead (E143)",
            places: lookups.state,
        },
        Count {
            name: "main_thread_waits",
            what: "calls that may wait on the main thread",
            instead: "read, write and ask the disk on a lane such as ide_core::lane::DISK or READS and hand the answer \
                      back by id, take an answer in a callback or with a deadline, or call main_guard::blocking first \
                      in a function only workers run (E197, E513)",
            places: places(ws, in_app, |b: blocking::Blocking| b.found),
        },
        Count {
            name: "selftest_pauses",
            what: "fixed pauses in the self-test",
            instead: "wait for the state the step needs with wait_until, wait_for, wait_drawn or next_turn, or check a \
                      non-event with stays",
            places: places(ws, pauses::in_selftest, |p: pauses::Pauses| p.found),
        },
        Count {
            name: "ignored_poison",
            what: "calls of lock_ignoring_poison",
            instead: "take lock_repairing with a repair that restores the data's consistency after a panic (E336)",
            places: places(ws, |_| true, |p: poison::IgnoredPoison| p.found),
        },
        Count {
            name: "test_waits",
            what: "polls and sleeps in test code",
            instead: "drive the time and the order of the work with ide_core::testing::Deterministic, or wait on a \
                      channel or barrier for the event itself (E354)",
            places: waits::count(ws),
        },
        Count {
            name: "unsafe_blocks",
            what: "unsafe blocks outside the UI binding",
            instead: "reach the system through a safe wrapper that already exists, such as one in ide-core",
            places: places(ws, |_| true, |u: unsafe_blocks::UnsafeBlocks| u.found),
        },
        Count {
            name: "string_errors",
            what: "errors as a bare String",
            instead: "give the error a type with a variant per cause that keeps its source (E335)",
            places: places(ws, in_product, |e: string_errors::StringErrors| e.found),
        },
        Count {
            name: "plan_numbers",
            what: "plan numbers in item docs and line comments",
            instead: "say the reason in words, and name the decision in the module's //! docs (E515)",
            places: comments::numbered(ws),
        },
    ];
    let dropped = swallowed::find(ws);
    let forms = [
        (Form::Default, "swallowed_errors", "errors dropped unseen"),
        (
            Form::Branch,
            "silent_branches",
            "branches on a failure that tell nobody",
        ),
        (
            Form::Test,
            "reasonless_tests",
            "questions that keep only whether a call went well",
        ),
        (Form::Discard, "discarded_results", "results thrown away"),
    ];
    counts.extend(forms.map(|(form, name, what)| Count {
        name,
        what,
        instead: "match on the error: show the user that it could not be read, log it with inspect_err(..) where a \
                  default is harmless, and let only NotFound mean that there is nothing (E508, E530)",
        places: swallowed::of_form(&dropped, form),
    }));
    counts
}

/// The lines `found` takes from the walk of each file of `ws` that `covers` takes in.
fn places<H: Hooks + Default>(
    ws: &Workspace,
    covers: impl Fn(&str) -> bool,
    found: impl Fn(H) -> Vec<usize>,
) -> Places {
    let covered = ws.files.iter().filter(|source| covers(&source.relative));
    covered
        .map(|source| (source.relative.clone(), found(hooked(source, ws))))
        .filter(|(_, lines)| !lines.is_empty())
        .collect()
}

fn hooked<H: Hooks + Default>(source: &Source, ws: &Workspace) -> H {
    let mut hooks = H::default();
    walk(source, Some(&ws.index), &mut hooks);
    hooks
}

/// Whether the file at `relative` belongs to the app's AppKit code.
fn in_app(relative: &str) -> bool {
    let app = relative.starts_with("src/")
        && !relative.starts_with(&format!("{SELFTEST}/"))
        && relative != format!("{SELFTEST}.rs");
    app || in_app_ui_crate(relative)
}

/// Whether the file at `relative` is code of the app or of a crate rather than xtask's own tooling.
fn in_product(relative: &str) -> bool {
    relative.starts_with("src/") || relative.starts_with("crates/")
}

fn in_app_ui_crate(relative: &str) -> bool {
    let Some(rest) = relative.strip_prefix("crates/") else {
        return false;
    };
    APP_UI_CRATES
        .iter()
        .any(|name| rest.strip_prefix(name).is_some_and(|rest| rest.starts_with('/')))
}

/// The statics of the product that keep state.
fn stateful(ws: &Workspace) -> BTreeSet<Static> {
    let product = ws.files.iter().filter(|source| in_product(&source.relative));
    product
        .flat_map(|source| hooked::<statics::Statics>(source, ws).0)
        .collect()
}

/// The statics `found` that keep state but are not `allowed` to.
fn unlisted(allowed: &BTreeSet<Static>, found: &BTreeSet<Static>) -> Vec<String> {
    let new = found.difference(allowed).map(|(file, name)| {
        format!(
            "{file}: static {name} keeps state outside the app context (src/context.rs) and is not listed under \
             \"{STATICS_HEADING}\" in {INVENTORY}"
        )
    });
    new.collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::snippets;

    #[test]
    fn every_rule_and_every_ceiling_takes_part() {
        let ws = snippets(&[
            ("src/main.rs", "mod context;\nmod a;\nmod b;\n"),
            ("src/context.rs", "pub fn app() -> Rc<AppContext> { todo() }\n"),
            (
                "src/a.rs",
                "static S: Mutex<u8> = Mutex::new(0);\nfn f() {\n    /* a */\n    let b = \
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
        let problems = review(&ws, &Inventory::default()).join("\n");
        for expected in [
            "src/a.rs:4: the body of a block",
            "src/a.rs:5: the result of spawning",
            "src/a.rs:6: a thread started past",
            "src/a.rs:9: an error as a bare String",
            "src/a.rs: static S keeps state",
            "src/b.rs:5: std::fs::write in h writes over a file directly",
            "src/a.rs:11: a self-test module outside selftest_probe",
            "src/b.rs:1: fn now_ms copies the helper",
            "crates/ide-ui-export/src/lib.rs: the crate root has no //!",
            "crates/ide-ui-export/src/lib.rs:4: the test t never runs",
        ] {
            assert!(problems.contains(expected), "{expected} missing in\n{problems}");
        }
        let counts: Vec<(&str, usize)> = count(&ws).iter().map(|count| (count.name, count.total())).collect();
        assert_eq!(
            counts,
            [
                ("app_lookups", 1),
                ("state_lookups", 0),
                ("main_thread_waits", 4),
                ("selftest_pauses", 0),
                ("ignored_poison", 0),
                ("test_waits", 1),
                ("unsafe_blocks", 0),
                ("string_errors", 1),
                ("plan_numbers", 0),
                ("swallowed_errors", 0),
                ("silent_branches", 1),
                ("reasonless_tests", 1),
                ("discarded_results", 1),
            ]
        );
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
        let problems = review(&ws, &Inventory::default()).join("\n");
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
        let problems = review(&ws, &inventory(listed)).join("\n");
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
