//! A read-only tab with the differences between a file's version on disk and an editor's unsaved text, as a unified
//! diff with both line numbers.

use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};

use dispatch2::MainThreadBound;
use ide_document::merge::{self, ComparedLine, LineChange};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{AnyThread, MainThreadOnly};
use objc2_app_kit::{
    NSAccessibility, NSBackgroundColorAttributeName, NSColor, NSFont, NSFontAttributeName,
    NSForegroundColorAttributeName, NSTextStorage, NSTextView, NSUserInterfaceLayoutDirection, NSWorkspace,
};
use objc2_foundation::{NSAttributedString, NSMutableAttributedString, NSRange, NSString};
use splat_i18n::{t, tf};

use crate::util::{constant, ns};
use ide_ui_common::util::{main_soon, spawn};
use ide_ui_common::workspace_host::{Tabs, Workspace};

mod marks;

/// Unchanged lines shown around each change.
const CONTEXT: usize = 3;
/// Up to this many lines the marks inside them are made before the tab shows.
const MARK_AT_ONCE: usize = 600;
const MARK_AT_ONCE_TIME: Duration = Duration::from_millis(20);
/// How long marking a longer comparison may take on its own thread.
const MARK_BUDGET: Duration = Duration::from_millis(200);

/// The text views of the open comparison tabs, by tab key.
#[derive(Default)]
pub(crate) struct Comparisons {
    shown: RefCell<Vec<(String, Weak<NSTextView>)>>,
}

/// One comparison of a tab: the names of its two sides and their texts.
struct Part<'a> {
    old_label: &'a str,
    new_label: &'a str,
    old: &'a str,
    new: &'a str,
}

/// Shows the differences between `disk`, the file's version, and `buffer`, the editor's text, in a tab of
/// `workspace`, the one it showed before for `path` if there is one.
pub(crate) fn show(cx: &crate::State, workspace: &Workspace, path: &Path, disk: &str, buffer: &str) {
    let name = super::display_name(path);
    let part = Part {
        old_label: t("auf der Platte"),
        new_label: t("in diesem Editor"),
        old: disk,
        new: buffer,
    };
    show_parts(
        cx,
        workspace,
        format!("compare:{}", path.display()),
        &tf("{} (Platte ↔ Editor)", &[&name]),
        &tf("Unterschiede zwischen der Platte und dem Editor: {}", &[&name]),
        &[part],
    );
}

/// Shows the lines `base` both sides of a git conflict in `path` started from against `ours` and against `theirs`, in
/// a tab of `workspace` (E345).
pub(crate) fn show_base(cx: &crate::State, workspace: &Workspace, path: &Path, base: &str, ours: &str, theirs: &str) {
    let name = super::display_name(path);
    let parts = [
        Part {
            old_label: t("Basis"),
            new_label: t("Unsere"),
            old: base,
            new: ours,
        },
        Part {
            old_label: t("Basis"),
            new_label: t("Ihre"),
            old: base,
            new: theirs,
        },
    ];
    show_parts(
        cx,
        workspace,
        format!("compare-base:{}", path.display()),
        &tf("{} (Basis ↔ Unsere, Ihre)", &[&name]),
        &tf("Unterschiede zur Basis des Konflikts: {}", &[&name]),
        &parts,
    );
}

/// Shows `parts` one below the other in a read-only tab titled `title` under `key`, replacing the one it showed
/// before.
fn show_parts(cx: &crate::State, workspace: &Workspace, key: String, title: &str, label: &str, parts: &[Part<'_>]) {
    let mtm = workspace.mtm();
    if let Some(id) = workspace.tab_with_key(&key) {
        workspace.close_tab(id);
    }
    let scroll = NSTextView::scrollableTextView(mtm);
    let Some(text_view) = scroll
        .documentView()
        .and_then(|view| view.downcast::<NSTextView>().ok())
    else {
        return;
    };
    text_view.setEditable(false);
    text_view.setSelectable(true);
    text_view.setTextContainerInset(objc2_foundation::NSSize::new(12.0, 10.0));
    text_view.setUserInterfaceLayoutDirection(NSUserInterfaceLayoutDirection::LeftToRight);
    text_view.setAccessibilityLabel(Some(&ns(label)));
    let text = NSMutableAttributedString::new();
    let mut marked = Vec::new();
    for part in parts {
        if text.length() > 0 {
            text.appendAttributedString(&NSAttributedString::from_nsstring(&ns("\n")));
        }
        let at = text.length();
        let hunks = merge::compare(part.old, part.new, CONTEXT);
        let (styled, placed) = styled_between(&hunks, part.old_label, part.new_label);
        text.appendAttributedString(&styled);
        let placed = placed
            .into_iter()
            .map(|place| marks::Placed {
                row: place.row + at,
                text: place.text + at,
            })
            .collect();
        marked.push((hunks, placed));
    }
    // SAFETY: The text view made by `scrollableTextView` owns its text system; asking for the storage keeps TextKit 2.
    if let Some(storage) = unsafe { text_view.textStorage() } {
        storage.setAttributedString(&text);
        for (hunks, placed) in marked {
            mark(&text_view, &storage, hunks, placed);
        }
    }
    {
        let mut shown = cx.editor().comparisons.shown.borrow_mut();
        shown.retain(|(k, view)| *k != key && view.load().is_some());
        shown.push((key.clone(), Weak::from(&*text_view)));
    }
    workspace.add_tab(crate::host::style().comparison, Some(key), title, scroll.into_super());
}

/// Marks the words and moved blocks of `hunks` in the comparison `storage` holds: at once for a short one, on a thread
/// of its own for a long one, whose answer only counts while `view` still shows that text.
pub(crate) fn mark(
    view: &NSTextView,
    storage: &NSTextStorage,
    hunks: Vec<Vec<ComparedLine>>,
    placed: Vec<marks::Placed>,
) {
    if placed.len() <= MARK_AT_ONCE {
        let marked = marks::find(&hunks, &placed, Instant::now() + MARK_AT_ONCE_TIME);
        marks::apply(storage, &marked);
        return;
    }
    let length = storage.length();
    let view = MainThreadBound::new(Weak::from(view), view.mtm());
    let started = spawn("comparison marks", move || {
        let marked = marks::find(&hunks, &placed, Instant::now() + MARK_BUDGET);
        main_soon(move || {
            let Some(mtm) = ide_core::main_thread::marker() else {
                return;
            };
            let Some(view) = view.into_inner(mtm).load() else {
                return;
            };
            // SAFETY: The text view made by `scrollableTextView` owns its text system; asking for the storage keeps
            // TextKit 2.
            if let Some(storage) = unsafe { view.textStorage() }
                && storage.length() == length
            {
                marks::apply(&storage, &marked);
            }
        });
    });
    if let Err(why) = started {
        ide_core::diag::report("marking the lines of a comparison", why.0);
    }
}

/// The comparison of the file on disk with the editor as text, and where each compared line stands in it.
#[cfg(test)]
fn styled(hunks: &[Vec<ComparedLine>]) -> (Retained<NSMutableAttributedString>, Vec<marks::Placed>) {
    styled_between(hunks, t("auf der Platte"), t("in diesem Editor"))
}

/// The comparison as text: a line naming each side, `old` and `new`, then each run of changes with its line numbers;
/// and where each compared line stands in it.
pub(crate) fn styled_between(
    hunks: &[Vec<ComparedLine>],
    old: &str,
    new: &str,
) -> (Retained<NSMutableAttributedString>, Vec<marks::Placed>) {
    let size = crate::host::settings().font_size;
    let font = NSFont::monospacedSystemFontOfSize_weight(size, constant!(objc2_app_kit::NSFontWeightRegular));
    let mut text = String::new();
    let mut quiet = Vec::new();
    let mut shaded = Vec::new();
    let mut placed = Vec::new();
    let push = |text: &mut String, line: &str| {
        let start = text.encode_utf16().count();
        text.push_str(line);
        text.push('\n');
        NSRange::new(start, line.encode_utf16().count())
    };
    quiet.push(push(&mut text, &format!("− {old}")));
    quiet.push(push(&mut text, &format!("+ {new}")));
    if hunks.is_empty() {
        quiet.push(push(&mut text, t("Keine Unterschiede.")));
    }
    for hunk in hunks {
        let header = format!(
            "@@ −{} +{} @@",
            hunk.iter().find_map(|l| l.old).unwrap_or(0),
            hunk.iter().find_map(|l| l.new).unwrap_or(0)
        );
        quiet.push(push(&mut text, ""));
        quiet.push(push(&mut text, &header));
        for line in hunk {
            let number = |n: Option<usize>| n.map_or_else(String::new, |n| n.to_string());
            let mark = match line.change {
                LineChange::Same => ' ',
                LineChange::Removed => '−',
                LineChange::Added => '+',
            };
            let prefix = format!("{:>5} {:>5} {mark} ", number(line.old), number(line.new));
            let range = push(&mut text, &format!("{prefix}{}", line.text));
            placed.push(marks::Placed {
                row: range.location,
                text: range.location + prefix.encode_utf16().count(),
            });
            if line.change != LineChange::Same {
                shaded.push((range, line.change));
            }
        }
    }
    let styled = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&text));
    let whole = NSRange::new(0, text.encode_utf16().count());
    let set = |key: &NSString, value: &AnyObject, range: NSRange| {
        // SAFETY: Each key is AppKit's attribute key for a value of the type passed with it.
        unsafe { styled.addAttribute_value_range(key, value, range) };
    };
    set(constant!(NSFontAttributeName), &font, whole);
    set(constant!(NSForegroundColorAttributeName), &NSColor::textColor(), whole);
    for range in quiet {
        set(
            constant!(NSForegroundColorAttributeName),
            &NSColor::secondaryLabelColor(),
            range,
        );
    }
    for (range, change) in shaded {
        set(constant!(NSBackgroundColorAttributeName), &background(change), range);
    }
    (styled, placed)
}

/// The shade of a removed or added line, stronger with Increase Contrast, as in the Git diff tab.
fn background(change: LineChange) -> Retained<NSColor> {
    let strong = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
    let alpha = if strong { 0.32 } else { 0.16 };
    match change {
        LineChange::Added => NSColor::systemGreenColor(),
        _ => NSColor::systemRedColor(),
    }
    .colorWithAlphaComponent(alpha)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_names_both_sides_and_numbers_each_line() {
        let (styled, placed) = styled(&merge::compare("a\nb\n", "a\nB\n", 3));
        assert_eq!(placed.len(), 3);
        let text = styled.string().to_string();
        assert!(text.starts_with(&format!("− {}\n+ {}\n", t("auf der Platte"), t("in diesem Editor"))));
        assert!(text.contains("@@ −1 +1 @@\n"), "{text}");
        assert!(text.contains("    2       − b\n"), "{text}");
        assert!(text.contains("          2 + B\n"), "{text}");
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
