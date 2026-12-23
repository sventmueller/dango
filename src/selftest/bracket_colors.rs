//! The `bracket-colors` scenario (E351): nested brackets take the colour of their depth and a closing one without a
//! partner turns red; with the setting off they keep the colours of the code around them.

use std::path::PathBuf;

use ide_core::settings::Settings;
use ide_ui_editor::keys;
use objc2::rc::Retained;

use super::helpers::{self, wait_until};
use super::{check, finish, give_up, give_up_saying, snapshot};
use crate::editor::{self, EditorTextView};
use ide_ui_editor::probe::BracketSeen;

const SCENARIO: &str = "bracket-colors";
const PROJECT: &str = "bracket-colors-project";
const FILE: &str = "nested.rs";
const SOURCE: &str = "fn main() {\n    let pairs = vec![(1, 2), (3, 4)];\n    print(pairs);\n}\n)\n";
/// The line of the nested brackets and that of the one without a partner, from 0.
const NESTED: usize = 1;
const STRAY: usize = 4;

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn editor_view() -> Option<Retained<EditorTextView>> {
    editor::editor_for(&*helpers::window_of(&root())?, &root().join(FILE))
}

fn brackets(line: usize) -> Vec<BracketSeen> {
    editor_view()
        .map(|v| ide_ui_editor::probe::brackets_shown(&v, line))
        .unwrap_or_default()
}

fn depths(line: usize) -> Vec<u32> {
    brackets(line).iter().map(|b| b.depth).collect()
}

/// Whether every bracket of both lines shows its colour, or none does.
fn all_coloured(coloured: bool) -> bool {
    let (nested, stray) = (brackets(NESTED), brackets(STRAY));
    !nested.is_empty() && !stray.is_empty() && nested.iter().chain(&stray).all(|b| b.coloured == coloured)
}

pub(crate) fn run() {
    helpers::open_project(SCENARIO, PROJECT, &[(FILE, SOURCE)], |_| {
        helpers::wait_for_editor(&root(), &root().join(FILE), |view| {
            if view.is_none() {
                return give_up(SCENARIO, "the file opens in an editor");
            }
            wait_until(|| all_coloured(true), coloured);
        });
    });
}

fn coloured(ok: bool) {
    check(
        "the nested brackets have their depths: [ 2, ( 3, ) 3, ( 3, ) 3, ] 2",
        depths(NESTED) == [2, 3, 3, 3, 3, 2],
        format!("{:?}", brackets(NESTED)),
    );
    let stray = brackets(STRAY);
    check(
        "the closing bracket without a partner is known to have none",
        stray.len() == 1 && stray.iter().all(|b| b.missing && b.depth == 0),
        format!("{stray:?}"),
    );
    check(
        "every bracket shows the colour of its depth, and the one without a partner red",
        ok,
        format!("{:?} / {stray:?}", brackets(NESTED)),
    );
    if let Some(window) = editor_view().and_then(|v| v.window()) {
        snapshot(&window, "bracket-colors");
    }
    if let Err(error) = Settings::load_user().set(&keys::BRACKET_COLORS, &false) {
        return give_up_saying(SCENARIO, "the bracket colours are turned off", error.to_string());
    }
    wait_until(|| all_coloured(false), off);
}

fn off(ok: bool) {
    check(
        "with the setting off, no bracket keeps a colour of its own",
        ok,
        format!("{:?} / {:?}", brackets(NESTED), brackets(STRAY)),
    );
    if let Some(window) = editor_view().and_then(|v| v.window()) {
        snapshot(&window, "bracket-colors-off");
    }
    if let Err(error) = Settings::load_user().set(&keys::BRACKET_COLORS, &true) {
        return give_up_saying(SCENARIO, "the bracket colours are turned on again", error.to_string());
    }
    finish(SCENARIO);
}
