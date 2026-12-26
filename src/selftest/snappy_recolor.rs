//! The `snappy-recolor` scenario: `/*` typed at the top of 10 000 lines turns every line below into a comment and
//! deleting it turns them back, and the colouring holds the main thread no longer than a keystroke that colours no
//! other line; scrolled to the end meanwhile, the lines on screen show the comment's colour. Measured with the stall
//! detector as `snappy-tree` is.

use std::path::PathBuf;
use std::time::Duration;

use ide_ui_common::util::stall;
use objc2::rc::Retained;
use objc2_foundation::NSRange;
use splat_markdown::code::CodeToken;

use super::snappy::{budget, measure, record};
use super::{check, finish, give_up, helpers};
use crate::editor::EditorTextView;
use crate::selftest::helpers::editor_in;

const SCENARIO: &str = "snappy-recolor";
const PROJECT: &str = "snappy-recolor-project";
const FILE: &str = "big.js";
const FUNCTIONS: usize = 2000;
/// How much longer than a plain keystroke's the longest main thread step of a recolouring may take: half a frame at
/// 60 Hz.
const EXTRA: Duration = Duration::from_millis(8);
/// How long colouring 10 000 lines may take in slices on a busy Mac.
const COLOURED: Duration = Duration::from_secs(20);

/// Ten thousand lines of small functions.
fn code() -> String {
    (0..FUNCTIONS)
        .map(|n| format!("function f{n}(x) {{\n  // f{n}\n  const y = x + {n};\n  return y;\n}}\n"))
        .collect()
}

fn root() -> PathBuf {
    helpers::root(PROJECT)
}

fn big() -> Option<Retained<EditorTextView>> {
    let controller = helpers::window_of(&root())?;
    editor_in(&controller, &root().join(FILE))
}

/// Whether the word `const` in the lines on screen is all in the colour of `token`.
fn screen_coloured(view: &EditorTextView, token: CodeToken) -> bool {
    let lines = ide_ui_editor::probe::visible_line_range(view);
    let mut consts = lines.filter(|line| line % 5 == 2).peekable();
    consts.peek().is_some()
        && consts.all(|line| {
            view.line_start(line)
                .is_some_and(|start| ide_ui_editor::probe::coloured_as(view, start + 2, token))
        })
}

fn settled(view: &EditorTextView) -> bool {
    view.document().is_highlighted() && ide_ui_editor::probe::colours_painted(view)
}

/// Runs `then` once the editor `view` finds has painted its colours and the app's windows are drawn, which ends the
/// work a keystroke starts in a plain editor: the end of a plain keystroke's measurement and the quiet a measured part
/// starts in.
pub(super) fn quiet(view: fn() -> Option<Retained<EditorTextView>>, then: impl FnOnce() + 'static) {
    helpers::wait_within(
        COLOURED,
        move || view().is_some_and(|v| settled(&v)),
        move |_| helpers::wait_windows_drawn(then),
    );
}

pub(super) fn delete(view: &EditorTextView, range: NSRange) {
    use objc2_app_kit::NSStandardKeyBindingResponding;
    view.setSelectedRange(range);
    let text_view: &objc2_app_kit::NSTextView = view;
    // SAFETY: A selector of the standard key bindings, which the text view answers, as a key press sends it.
    unsafe { text_view.doCommandBySelector(objc2::sel!(deleteBackward:)) };
}

/// Checks that the longest main thread step since `measure` stays within the run's bound and, in a timed run, took at
/// most `EXTRA` more than a plain keystroke's.
pub(super) fn no_longer(name: &'static str, done: bool, plain: Duration) {
    let worst = stall::take_worst();
    // A text whose plain keystroke TextKit already holds above a frame keeps the bound of such parts.
    let bound = if plain + EXTRA < budget() {
        budget()
    } else {
        super::snappy::appkit_budget()
    };
    record(name, &[worst]);
    // Only a timed run's single steps compare; in a debug or coverage build both are noise, and the bound holds alone.
    let beside_plain = !super::snappy::timed_run() || worst <= plain + EXTRA;
    check(
        name,
        done && beside_plain && worst < bound,
        format!(
            "coloured through: {done}, the longest step took {} ms, a plain keystroke's {} ms",
            worst.as_millis(),
            plain.as_millis()
        ),
    );
}

pub(crate) fn run() {
    let code = code();
    helpers::open_project(SCENARIO, PROJECT, &[(FILE, &code)], |_| {
        helpers::wait_for_editor(&root(), &root().join(FILE), |view| {
            let Some(view) = view else {
                return give_up(SCENARIO, "the file of 10 000 lines opens");
            };
            helpers::wait_within(COLOURED, move || settled(&view), |_| quiet(big, plain_keystroke));
        });
    });
}

/// Two keystrokes inside a name, as many as `/*` takes, which change the colour of no other line, for comparison.
fn plain_keystroke() {
    let Some(view) = big() else {
        return give_up(SCENARIO, "the big file opens in an editor");
    };
    measure();
    helpers::type_at(&view, NSRange::new(11, 0), "xy");
    quiet(big, || {
        let plain = stall::take_worst();
        if let Some(view) = big() {
            delete(&view, NSRange::new(11, 2));
        }
        quiet(big, move || open_comment(plain));
    });
}

fn open_comment(plain: Duration) {
    let Some(view) = big() else {
        return give_up(SCENARIO, "the big file opens in an editor");
    };
    check(
        "the lines on screen show their keywords before the edit",
        screen_coloured(&view, CodeToken::Keyword),
        format!("{:?}", ide_ui_editor::probe::visible_line_range(&view)),
    );
    measure();
    helpers::type_at(&view, NSRange::new(0, 0), "/*");
    helpers::wait_within(
        COLOURED,
        || big().is_some_and(|v| settled(&v)),
        move |done| {
            no_longer(
                "typing /* at the top of 10 000 lines colours them in slices as short as a keystroke's",
                done,
                plain,
            );
            scroll_to_end(plain);
        },
    );
}

fn scroll_to_end(plain: Duration) {
    let Some(view) = big() else {
        return give_up(SCENARIO, "the big file opens in an editor");
    };
    measure();
    let near_end = view.line_start(FUNCTIONS * 5 - 40).unwrap_or(0);
    view.scrollRangeToVisible(NSRange::new(near_end, 0));
    helpers::wait_within(
        COLOURED,
        || big().is_some_and(|v| settled(&v) && screen_coloured(&v, CodeToken::Comment)),
        move |shown| {
            check(
                "scrolled to the end, the lines on screen show the comment's colour",
                shown,
                big()
                    .map(|v| format!("{:?}", ide_ui_editor::probe::visible_line_range(&v)))
                    .unwrap_or_default(),
            );
            // The jump draws a whole new screen, which has the budget of a jump, as `snappy-recolor-markdown` does.
            super::snappy::measured_within(
                "colouring the lines scrolled to never holds up input",
                "the scroll to the end",
                super::snappy::JUMP_BUDGET,
            );
            close_comment(plain);
        },
    );
}

fn close_comment(plain: Duration) {
    let Some(view) = big() else {
        return give_up(SCENARIO, "the big file opens in an editor");
    };
    measure();
    delete(&view, NSRange::new(0, 2));
    helpers::wait_within(
        COLOURED,
        || big().is_some_and(|v| settled(&v) && screen_coloured(&v, CodeToken::Keyword)),
        move |done| {
            no_longer(
                "deleting the /* again colours the lines back in slices as short as a keystroke's",
                done,
                plain,
            );
            finish(SCENARIO);
        },
    );
}
