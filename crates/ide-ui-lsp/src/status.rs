//! The line under an editor: how many problems its file has, what its language server is doing, and the one offer to
//! install a missing server.

use objc2::rc::Retained;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{
    NSBox, NSBoxType, NSButton, NSCellImagePosition, NSControlSize, NSFont, NSLayoutConstraintOrientation,
    NSLineBreakMode, NSStackView, NSStackViewGravity, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSEdgeInsets;
use splat_i18n::{t, tf};

use crate::editor::{Editor, state_of};
use crate::held::marks::Severity;
use crate::held::status::{Action, Bar};
use crate::servers::server_of;
use crate::{LspState, standing};
use ide_ui_common::paint;
use ide_ui_common::util::{activate, label, ns, pin_inset, set_action, symbol};

pub const HEIGHT: f64 = 24.0;

/// The bar of `view`, with a line above it.
pub fn bar(mtm: MainThreadMarker, view: &dyn Editor) -> Retained<NSView> {
    // SAFETY: A nil target until `set_action` below, which checks that the view answers the action.
    let problems = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
    problems.setBordered(false);
    problems.setImagePosition(NSCellImagePosition::ImageLeading);
    problems.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    problems.setToolTip(Some(&ns(t("Zum nächsten Problem"))));
    set_action(&problems, view, sel!(ideNextProblem:));
    // SAFETY: A nil target and action until `set_action` aims the button at the view, which answers it.
    let crumbs = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
    crumbs.setBordered(false);
    crumbs.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    crumbs.setToolTip(Some(&ns(t("Gehe zu Symbol …"))));
    crumbs.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    crumbs.setContentCompressionResistancePriority_forOrientation(150.0, NSLayoutConstraintOrientation::Horizontal);
    set_action(&crumbs, view, sel!(ideSymbols:));
    crumbs.setHidden(true);
    let server = label(mtm, "");
    server.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    server.setTextColor(Some(&paint::text_muted()));
    server.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    server.setContentCompressionResistancePriority_forOrientation(100.0, NSLayoutConstraintOrientation::Horizontal);
    // SAFETY: A nil target and action until `set_action` aims the button at the view, which answers it.
    let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
    button.setControlSize(NSControlSize::Small);
    button.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    set_action(&button, view, sel!(ideLspAction:));
    button.setHidden(true);
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(ide_ui_common::style::space::L);
    // A view that holds others, such as dictation's microphone, grows as readily as the gap between the two sides, so
    // the gap gives way first and the trailing items stay at the trailing edge.
    stack.setHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    stack.setEdgeInsets(NSEdgeInsets {
        top: 0.0,
        left: 10.0,
        bottom: 0.0,
        right: 10.0,
    });
    stack.addView_inGravity(&problems, NSStackViewGravity::Leading);
    stack.addView_inGravity(&crumbs, NSStackViewGravity::Leading);
    stack.addView_inGravity(&server, NSStackViewGravity::Leading);
    stack.addView_inGravity(&button, NSStackViewGravity::Trailing);
    view.status_items(&stack);
    let line = NSBox::new(mtm);
    line.setBoxType(NSBoxType::Separator);
    let container = NSView::new(mtm);
    container.addSubview(&line);
    container.addSubview(&stack);
    line.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        line.leadingAnchor().constraintEqualToAnchor(&container.leadingAnchor()),
        line.trailingAnchor()
            .constraintEqualToAnchor(&container.trailingAnchor()),
        line.topAnchor().constraintEqualToAnchor(&container.topAnchor()),
    ]);
    let below_line = objc2_foundation::NSEdgeInsets {
        top: 1.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    };
    pin_inset(&stack, &container, below_line);
    view.lsp().borrow_mut().status = Some(Bar {
        problems,
        crumbs,
        server,
        button,
        shown: std::cell::RefCell::default(),
    });
    refresh(view);
    container
}

/// Shows the current problem counts and the state of the server.
pub fn refresh(view: &dyn Editor) {
    refresh_in(&state_of(view), view);
}

/// Shows the problem counts and the server's state, as `refresh` does, with the crate's `state` at hand.
pub(crate) fn refresh_in(state: &LspState, view: &dyn Editor) {
    let counts = problem_counts(state, view);
    let (mut text, action) = standing::server_status(state, view);
    if let Some(note) = view.lsp().borrow().note.clone() {
        text = note;
    }
    let crumbs = breadcrumbs(view).join(" › ");
    let view_state = view.lsp().borrow();
    let Some(bar) = view_state.status.as_ref() else { return };
    let shown = (counts, text.clone(), crumbs.clone(), action);
    if bar.shown.borrow().as_ref() == Some(&shown) {
        return;
    }
    *bar.shown.borrow_mut() = Some(shown);
    match counts {
        None => bar.problems.setHidden(true),
        Some((errors, warnings)) => {
            bar.problems.setHidden(false);
            bar.problems.setTitle(&ns(&problems_text(errors, warnings)));
            let (name, color) = if errors > 0 {
                ("xmark.octagon.fill", paint::red())
            } else if warnings > 0 {
                ("exclamationmark.triangle.fill", paint::orange())
            } else {
                ("checkmark.circle", paint::text_muted())
            };
            bar.problems.setImage(symbol(name, t("Probleme")).as_deref());
            bar.problems.setContentTintColor(Some(&color));
        }
    }
    bar.crumbs.setHidden(crumbs.is_empty());
    bar.crumbs.setTitle(&ns(&crumbs));
    bar.server.setStringValue(&ns(&text));
    bar.server.setToolTip(Some(&ns(&text)));
    bar.button.setHidden(action == Action::None);
    bar.button.setTitle(&ns(action.title()));
}

/// Counts of the problems `view` shows, errors first, or `None` when it shows none and no server watches its document.
fn problem_counts(state: &LspState, view: &dyn Editor) -> Option<(usize, usize)> {
    if view.lsp().borrow().marks.is_empty() {
        server_of(state, view)?;
    }
    let view_state = view.lsp().borrow();
    let errors = view_state
        .marks
        .iter()
        .filter(|m| m.item.severity == Severity::Error)
        .count();
    let warnings = view_state
        .marks
        .iter()
        .filter(|m| m.item.severity == Severity::Warning)
        .count();
    Some((errors, warnings))
}

/// The names of the symbols around the cursor, outermost first.
fn breadcrumbs(view: &dyn Editor) -> Vec<String> {
    let cursor = view.selectedRange().location;
    view.lsp()
        .borrow()
        .crumbs
        .iter()
        .filter(|c| c.range().start <= cursor && cursor <= c.range().end)
        .map(|c| c.item.name.clone())
        .collect()
}

fn problems_text(errors: usize, warnings: usize) -> String {
    let errors = match errors {
        0 => None,
        1 => Some(t("1 Fehler").to_string()),
        n => Some(tf("{} Fehler", &[&n.to_string()])),
    };
    let warnings = match warnings {
        0 => None,
        1 => Some(t("1 Warnung").to_string()),
        n => Some(tf("{} Warnungen", &[&n.to_string()])),
    };
    match (errors, warnings) {
        (None, None) => t("Keine Probleme").to_string(),
        (Some(one), None) | (None, Some(one)) => one,
        (Some(errors), Some(warnings)) => format!("{errors}, {warnings}"),
    }
}

/// Says `text` in the status bar of `view` for a few seconds, in place of the server's state.
pub fn note(view: &dyn Editor, text: &str) {
    view.lsp().borrow_mut().note = Some(text.to_string());
    refresh(view);
    let serial = view.lsp().borrow().serial;
    let said = text.to_string();
    ide_ui_common::util::main_after(std::time::Duration::from_secs(6), move || {
        if let Some(view) = crate::host::find_editor(serial) {
            let same = view.lsp().borrow().note.as_deref() == Some(said.as_str());
            if same {
                view.lsp().borrow_mut().note = None;
                refresh(&*view);
            }
        }
    });
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
