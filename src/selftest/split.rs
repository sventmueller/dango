//! Part of the `markdown` scenario: a Markdown file and its preview share their tab half and half, keep that share
//! as the window narrows and the one the user drags to; the format bar spans both in place of the preview's badge, and
//! its preview switch closes just the preview (E195).

use std::path::Path;

use objc2_foundation::{NSRect, NSSize};
use splat_i18n::{t, tf};

use super::helpers::{tab, window_of};
use super::{check, snapshot};
use crate::markdown::Command;
use crate::window::{TabId, WindowController};

/// The share of the tab of `id` after the window took `narrower` points off its width; the window gets its width back.
fn share_when_narrower(controller: &WindowController, id: TabId, narrower: f64) -> Option<f64> {
    let window = controller.window()?;
    let frame = window.frame();
    let smaller = NSRect::new(
        frame.origin,
        NSSize::new(frame.size.width - narrower, frame.size.height),
    );
    let lay_out = || {
        if let Some(content) = window.contentView() {
            content.layoutSubtreeIfNeeded();
        }
    };
    window.setFrame_display(smaller, true);
    lay_out();
    let share = crate::window::share_of(controller, id);
    window.setFrame_display(frame, true);
    lay_out();
    share
}

fn near(share: Option<f64>, wanted: f64) -> bool {
    share.is_some_and(|share| (share - wanted).abs() < 0.02)
}

pub(super) fn run(root: &Path) {
    let Some(controller) = window_of(root) else { return };
    let Some(id) = tab(&controller, "lang.md") else {
        return check(
            "a document and its preview share their tab half and half",
            false,
            "no tab",
        );
    };
    if let Some(content) = controller.window().and_then(|w| w.contentView()) {
        content.layoutSubtreeIfNeeded();
    }
    let start = crate::window::share_of(&controller, id);
    let narrow = share_when_narrower(&controller, id, 200.0);
    check(
        "a document and its preview share their tab half and half, also in a narrower window",
        near(start, 0.5) && near(narrow, 0.5),
        format!("{start:?}, narrower {narrow:?}"),
    );
    crate::window::drag_share_of(&controller, id, 0.35);
    let dragged = crate::window::share_of(&controller, id);
    let kept = share_when_narrower(&controller, id, 200.0);
    check(
        "the share the user drags to stays as the window narrows",
        near(dragged, 0.35) && near(kept, 0.35),
        format!("{dragged:?}, narrower {kept:?}"),
    );
    crate::window::set_share_of(&controller, id, 0.5);
    if let Some(window) = controller.window() {
        snapshot(&window, "split");
    }
    let badges = crate::window::badges_of(&controller, id);
    let title = crate::window::format_bar_title(&controller, id);
    check(
        "the format bar spans document and preview, named after the document, and the preview has no badge",
        badges == [None, None] && title.as_deref() == Some("lang.md"),
        format!("{badges:?}, bar {title:?}"),
    );
    let preview_id = tab(&controller, &tf("Vorschau: {}", &["lang.md"]));
    let from_preview = preview_id.and_then(|preview| crate::window::format_bar_title(&controller, preview));
    check(
        "the format bar stays while the preview is in front",
        from_preview.as_deref() == Some("lang.md"),
        format!("{from_preview:?}"),
    );
    let export = crate::window::format_bar_export(&controller, id);
    let wanted = [t("PDF …"), t("HTML …"), t("Word …")].map(str::to_string).to_vec();
    check(
        "the format bar offers the export as PDF, HTML and Word",
        export
            .as_ref()
            .is_some_and(|(entries, enabled)| *entries == wanted && *enabled),
        format!("{export:?}"),
    );
    if let Some(button) = crate::window::format_bar_button(&controller, id, Command::Preview) {
        // SAFETY: A click with no sender, which the bar's action takes.
        unsafe { button.performClick(None) };
    }
    let left = crate::window::window_tabs(&controller);
    check(
        "the bar's preview switch closes the preview only, its document stays in the tab",
        left.iter().any(|docs| docs == &["lang.md".to_string()]),
        format!("{left:?}"),
    );
    let still = crate::window::format_bar_title(&controller, id);
    check(
        "the format bar stays over the document alone",
        still.as_deref() == Some("lang.md"),
        format!("{still:?}"),
    );
}
