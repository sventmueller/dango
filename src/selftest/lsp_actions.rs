//! The `lsp-actions` and `lsp-actions-go` scenarios (B14, E82, E84): a quick fix and signature help with the real
//! rust-analyzer and gopls. The cursor rests on a name that needs an import, the lightbulb shows on its line, the
//! actions open as a menu at the cursor and choosing the import applies it as one undo step; typing a call opens the
//! signature window with the first parameter set apart, a comma moves to the second, Esc closes it, and moving the
//! cursor out of the call closes it again. Without the server on this Mac the scenario reports itself skipped.

use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::sel;
use objc2_foundation::NSRange;

use super::helpers::utf16_offset_of as offset_of;
use super::{check, finish, give_up, give_up_saying, helpers, skip, snapshot};
use crate::editor::EditorTextView;
use crate::selftest::helpers::{editor_in, editors, servers};
use crate::window::{self, WindowController};

/// The longest the server may take to start, to index the project or to settle before a request.
const WAIT: Duration = Duration::from_secs(180);
/// The longest an answer may take once the server settled.
const ANSWER: Duration = Duration::from_secs(60);
/// How long the server must report no work to count as settled.
const SETTLE: Duration = Duration::from_secs(3);
/// Below the runner's limit for the scenario in `xtask/src/selftest.rs`, so it still writes its report.
const BUDGET: Duration = Duration::from_secs(540);

/// What one language's run uses.
struct Case {
    scenario: &'static str,
    server: &'static str,
    folder: &'static str,
    files: &'static [(&'static str, &'static str)],
    main: &'static str,
    /// The name the quick fix is for; the cursor rests inside it.
    unresolved: &'static str,
    /// How the import's action title starts, and what the text holds once it is applied.
    fix_title: &'static [&'static str],
    fixed: &'static str,
    /// Where a new line with a call goes, after this text; what is typed there up to the call's parenthesis.
    call_after: &'static str,
    call: &'static str,
    /// The first and the second parameter as the window sets them apart.
    first: &'static str,
    second: &'static str,
    /// What the run checks last before it ends.
    last: fn(),
}

const RUST: Case = Case {
    scenario: "lsp-actions",
    server: "rust-analyzer",
    folder: "actions-rust",
    files: &[
        (
            "Cargo.toml",
            "[package]\nname = \"actions\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        ),
        (
            "src/main.rs",
            "mod util;\n\nfn main() {\n    let map: HashMap<u32, u32> = HashMap::new();\n    let total = util::scale(2, 3);\n    let _ = (map, total);\n}\n",
        ),
        (
            "src/util.rs",
            "/// Multiplies.\npub fn scale(value: u32, factor: u32) -> u32 {\n    value * factor\n}\n",
        ),
    ],
    main: "src/main.rs",
    unresolved: "HashMap<u32",
    fix_title: &["Import `std::collections::HashMap`"],
    fixed: "use std::collections::HashMap;",
    call_after: "let _ = (map, total);",
    call: "let more = util::scale(",
    first: "value: u32",
    second: "factor: u32",
    last: done,
};

const GO: Case = Case {
    scenario: "lsp-actions-go",
    server: "gopls",
    folder: "actions-go",
    files: &[
        ("go.mod", "module example.com/actions\n\ngo 1.21\n"),
        (
            "main.go",
            "package main\n\nimport \"fmt\"\n\nfunc main() {\n\tfmt.Println(strings.ToUpper(\"a\"))\n\tfmt.Println(scale(2, 3))\n}\n\n// scale multiplies.\nfunc scale(value int, factor int) int {\n\treturn value * factor\n}\n",
        ),
    ],
    main: "main.go",
    unresolved: "strings.To",
    fix_title: &["Add import:"],
    fixed: "\"strings\"",
    call_after: "fmt.Println(scale(2, 3))",
    call: "x := scale(",
    first: "value int",
    second: "factor int",
    last: build_tags,
};

static CASE: OnceLock<&'static Case> = OnceLock::new();
static END: helpers::Deadline = helpers::Deadline::new();

fn case() -> &'static Case {
    CASE.get().copied().unwrap_or(&RUST)
}

fn root() -> PathBuf {
    helpers::root(case().folder)
}

fn project_window() -> Option<Retained<WindowController>> {
    window::for_project(&root())
}

fn main_view() -> Option<Retained<EditorTextView>> {
    let controller = project_window()?;
    editor_in(&controller, &root().join(case().main))
}

fn put_cursor(view: &EditorTextView, at: usize) {
    view.setSelectedRange(NSRange::new(at, 0));
}

fn quiet() -> bool {
    main_view()
        .and_then(|v| ide_ui_lsp::probe::quiet_for(&*v))
        .is_some_and(|q| q >= SETTLE)
}

/// Ends the scenario with the editors saved, so quitting asks nothing.
fn done() {
    let saved = ide_ui_editor::probe::save_all(&editors());
    check(
        "every editor is saved before quitting",
        saved,
        ide_ui_editor::probe::dirty_count(&editors()).to_string(),
    );
    finish(case().scenario);
}

/// gopls takes the build tags the project's settings file sets as soon as the file changes, without a restart.
fn build_tags() {
    let file = ide_core::settings::Settings::project_file(&root());
    let written = file.parent().is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
        && std::fs::write(&file, r#"{"goBuildTags": "integration"}"#).is_ok();
    let flags = || {
        main_view()
            .and_then(|v| ide_ui_lsp::probe::server_settings(&*v))
            .map(|s| s["gopls"]["buildFlags"].clone())
    };
    END.poll(
        ANSWER,
        move || flags() == Some(serde_json::json!(["-tags=integration"])),
        move |ok, took| {
            check(
                "gopls takes the build tags the project's settings file sets, without a restart",
                written && ok,
                format!("after {:.1} s: {:?}", took.as_secs_f64(), flags()),
            );
            done();
        },
    );
}

pub(crate) fn run_rust() {
    run(&RUST);
}

pub(crate) fn run_go() {
    run(&GO);
}

fn run(chosen: &'static Case) {
    let _ = CASE.set(chosen);
    END.start(BUDGET);
    helpers::open_project(chosen.scenario, chosen.folder, chosen.files, opened);
}

fn opened(controller: Retained<WindowController>) {
    let chosen = case();
    controller.tabs().open_file(&root().join(chosen.main));
    END.poll(
        WAIT,
        // An editor gets its server's slot a moment after it opens, later under coverage.
        || {
            main_view().is_some_and(|v| {
                !matches!(ide_ui_lsp::probe::server_running(&*v), Ok(false))
                    && ide_ui_lsp::probe::server_running(&*v) != Err("no server for the document".into())
            })
        },
        |_, _| started(),
    );
}

fn started() {
    let Some(view) = main_view() else {
        return give_up(case().scenario, "the file opens in an editor");
    };
    match ide_ui_lsp::probe::server_running(&*view) {
        Err(why) if why == "missing" => {
            skip(
                case().scenario,
                "the language server is there",
                format!("{} is missing", case().server),
            );
        }
        Ok(true) => {
            check("the language server starts", true, case().server);
            END.poll(WAIT, quiet, |_, took| rest_on_name(took));
        }
        other => {
            give_up_saying(case().scenario, "the language server starts", format!("{other:?}"));
        }
    }
}

/// Puts the cursor into the unresolved name and waits for the bulb on its line.
fn rest_on_name(settled: Duration) {
    let Some(view) = main_view() else {
        return helpers::gone();
    };
    let Some(at) = offset_of(&view, case().unresolved, 2) else {
        return give_up(case().scenario, "the unresolved name is in the file");
    };
    put_cursor(&view, at - 1);
    put_cursor(&view, at);
    let line = view.document().text().to_string()[..]
        .split('\n')
        .position(|l| l.contains(case().unresolved))
        .unwrap_or(0);
    END.poll(
        ANSWER,
        move || main_view().is_some_and(|v| ide_ui_lsp::bulb_line(&*v) == Some(line)),
        move |ok, took| {
            let Some(view) = main_view() else {
                return helpers::gone();
            };
            let bulb = ide_ui_lsp::probe::code_action_menu::bulb(&*view);
            check(
                "a lightbulb shows on the cursor's line once it rests",
                ok && bulb.is_some(),
                format!(
                    "settled after {:.1} s, waited {:.1} s: {bulb:?}",
                    settled.as_secs_f64(),
                    took.as_secs_f64()
                ),
            );
            check(
                "VoiceOver names the lightbulb",
                bulb.is_some_and(|(label, _)| label == splat_i18n::t("Aktionen für diese Stelle")),
                "",
            );
            helpers::picture_of(&root(), &format!("{}-bulb", case().scenario));
            typing_hides_the_bulb(&view);
        },
    );
}

/// A keystroke takes the bulb away until the cursor rests again.
fn typing_hides_the_bulb(view: &EditorTextView) {
    let before = view.document().text().to_string();
    let cursor = view.selectedRange().location;
    ide_ui_editor::probe::type_text(view, "x");
    let gone = ide_ui_lsp::bulb_line(view).is_none();
    if let Some(undo) = view.undoManager() {
        undo.undo();
    }
    put_cursor(view, cursor);
    check(
        "a keystroke takes the bulb away at once",
        gone && view.document().text().to_string() == before,
        "",
    );
    ide_ui_lsp::probe::code_action_menu::forget(&servers());
    let wanted = case().fix_title;
    END.poll(
        ANSWER,
        || main_view().is_some_and(|v| ide_ui_lsp::bulb_line(&*v).is_some()),
        move |_, _| {
            if let Some(view) = main_view() {
                ide_ui_lsp::code_actions(&*view, ide_ui_lsp::ActionKind::Fixes);
            }
            END.poll(
                ANSWER,
                move || {
                    main_view()
                        .and_then(|v| ide_ui_lsp::probe::code_action_menu::shown(&*v))
                        .is_some_and(|titles| titles.iter().any(|t| wanted.iter().any(|w| t.starts_with(w))))
                },
                listed,
            );
        },
    );
}

fn listed(ok: bool, took: Duration) {
    let Some(view) = main_view() else {
        return helpers::gone();
    };
    let titles = ide_ui_lsp::probe::code_action_menu::shown(&*view).unwrap_or_default();
    check(
        "the quick fix menu at the cursor lists the import",
        ok,
        format!("waited {:.1} s: {}", took.as_secs_f64(), titles.join(" | ")),
    );
    let before = view.document().text().to_string();
    let chosen = case()
        .fix_title
        .iter()
        .find(|w| titles.iter().any(|t| t.starts_with(**w)))
        .is_some_and(|w| ide_ui_lsp::probe::code_action_menu::choose(&servers(), w));
    END.poll(
        ANSWER,
        || main_view().is_some_and(|v| v.document().text().to_string().contains(case().fixed)),
        move |ok, took| {
            let Some(view) = main_view() else {
                return helpers::gone();
            };
            let after = view.document().text().to_string();
            check(
                "choosing the quick fix adds the import",
                chosen && ok,
                format!(
                    "waited {:.1} s: {}",
                    took.as_secs_f64(),
                    after.lines().take(4).collect::<Vec<_>>().join(" / ")
                ),
            );
            if let Some(undo) = view.undoManager() {
                undo.undo();
                let undone = view.document().text().to_string() == before;
                undo.redo();
                check("one undo takes the quick fix back", undone, "");
            }
            helpers::picture_of(&root(), &format!("{}-fixed", case().scenario));
            helpers::next_turn(call);
        },
    );
}

/// Types a call on a new line and waits for the signature window.
fn call() {
    let Some(view) = main_view() else {
        return helpers::gone();
    };
    let Some(end) = offset_of(&view, case().call_after, case().call_after.encode_utf16().count()) else {
        return give_up(case().scenario, "the line for the call is in the file");
    };
    put_cursor(&view, end);
    ide_ui_editor::probe::type_newline(&view);
    // The first argument follows in the same turn, before the server can answer the parenthesis.
    for c in case().call.chars().chain(std::iter::once('2')) {
        ide_ui_editor::probe::type_text(&view, &c.to_string());
    }
    END.poll(
        ANSWER,
        || {
            main_view()
                .and_then(|v| ide_ui_lsp::probe::signatures::shown(&*v))
                .is_some()
        },
        |ok, took| {
            let Some(view) = main_view() else {
                return helpers::gone();
            };
            let shown = ide_ui_lsp::probe::signatures::shown(&*view);
            check(
                "typing the call's parenthesis shows its signature, also when typing goes on before the server answers",
                ok,
                format!("waited {:.1} s: {shown:?}", took.as_secs_f64()),
            );
            check(
                "the first parameter is set apart and read out",
                shown.as_ref().is_some_and(|(_, active)| active == case().first),
                format!("{shown:?}"),
            );
            if let Some(panel) = ide_ui_lsp::probe::signatures::panel(&servers()) {
                snapshot(&panel, &format!("{}-signature-window", case().scenario));
            }
            helpers::picture_of(&root(), &format!("{}-signature", case().scenario));
            for c in ", ".chars() {
                ide_ui_editor::probe::type_text(&view, &c.to_string());
            }
            let second = case().second;
            END.poll(
                ANSWER,
                move || {
                    main_view()
                        .and_then(|v| ide_ui_lsp::probe::signatures::shown(&*v))
                        .is_some_and(|(_, active)| active == second)
                },
                second_parameter,
            );
        },
    );
}

fn second_parameter(ok: bool, took: Duration) {
    let Some(view) = main_view() else {
        return helpers::gone();
    };
    let shown = ide_ui_lsp::probe::signatures::shown(&*view);
    check(
        "after a comma the second parameter is set apart",
        ok,
        format!("waited {:.1} s: {shown:?}", took.as_secs_f64()),
    );
    let took_esc = ide_ui_lsp::command(&*view, sel!(cancelOperation:));
    check(
        "Esc closes the signature window",
        took_esc && ide_ui_lsp::probe::signatures::shown(&*view).is_none(),
        "",
    );
    ide_ui_lsp::signature_help(&*view);
    END.poll(
        ANSWER,
        || {
            main_view()
                .and_then(|v| ide_ui_lsp::probe::signatures::shown(&*v))
                .is_some()
        },
        |ok, _| {
            check("the menu item shows the signature again", ok, "");
            let Some(view) = main_view() else {
                return helpers::gone();
            };
            if let Some(start) = offset_of(&view, case().call, 0) {
                put_cursor(&view, start);
            }
            END.poll(
                ANSWER,
                || main_view().is_some_and(|v| ide_ui_lsp::probe::signatures::shown(&*v).is_none()),
                |ok, took| {
                    check(
                        "leaving the call closes the signature window",
                        ok,
                        format!("waited {:.1} s", took.as_secs_f64()),
                    );
                    if let Some(view) = main_view() {
                        let end = view.document().text().len_utf16();
                        put_cursor(&view, end);
                        if let Some(undo) = view.undoManager() {
                            while view.document().text().to_string().contains(case().call) && undo.canUndo() {
                                undo.undo();
                            }
                        }
                    }
                    (case().last)();
                },
            );
        },
    );
}
