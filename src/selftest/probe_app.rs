//! The probe's look at the app beyond its first window: the settings window and its picture, the interface texts, a
//! Markdown file with its preview, and a folder opened with the login shell's environment, which ends the run.

use std::time::Duration;

use objc2::MainThreadMarker;

use super::*;
use crate::selftest::helpers::editor_in;
use crate::window::app;

/// Settings, texts, opening a folder and the login shell's environment, which ends the run.
pub(super) fn run(mtm: MainThreadMarker) {
    ide_ui_settings::show(crate::window::app().settings(), mtm);
    let visible = ide_ui_settings::probe::window().is_some_and(|w| w.isVisible());
    check("the settings window opens", visible, "");
    // A window just shown still moves its toolbar's items into place, which a picture taken at once catches midway, so
    // the picture waits until two looks in a row find every view of the window in the same place.
    let last = std::cell::Cell::new(None);
    let still = move || {
        let places = ide_ui_settings::probe::window().map(|window| places_in(&window));
        let same = last.take() == places;
        last.set(places);
        same
    };
    helpers::wait_within(Duration::from_secs(5), still, move |_| {
        let picture = move || {
            if let Some(window) = ide_ui_settings::probe::window() {
                snapshot(&window, "probe-settings");
            }
            probe_texts_and_folder(mtm);
        };
        match ide_ui_settings::probe::window() {
            Some(window) => helpers::wait_drawn(&window, picture),
            None => picture(),
        }
    });
}

/// Where every view of `window`, its title bar's included, stands in the window.
fn places_in(window: &objc2_app_kit::NSWindow) -> Vec<objc2_foundation::NSRect> {
    fn collect(view: &objc2_app_kit::NSView, into: &mut Vec<objc2_foundation::NSRect>) {
        into.push(view.convertRect_toView(view.bounds(), None));
        for child in view.subviews().iter() {
            collect(&child, into);
        }
    }
    let mut places = Vec::new();
    if let Some(content) = window.contentView() {
        // SAFETY: The window's frame view, which holds the title bar and toolbar, outlives this call like the window.
        let frame = unsafe { content.superview() }.unwrap_or(content);
        collect(&frame, &mut places);
    }
    places
}

/// The interface texts, then a folder opened with the login shell's environment, which ends the run.
fn probe_texts_and_folder(mtm: MainThreadMarker) {
    check(
        "the interface texts load from the bundle",
        !crate::app::localized_strings().is_empty(),
        "",
    );
    let folder = ide_core::paths::home().join("probe-project");
    for (path, text) in [
        ("src/main.rs", "// Grüße, ünïcödé\nfn main() {}\n"),
        ("README.md", "# Probe\n"),
        (".gitignore", "target/\n"),
        ("target/ignored.txt", "x\n"),
    ] {
        let file = folder.join(path);
        let _ = std::fs::create_dir_all(file.parent().unwrap_or(&folder));
        let _ = std::fs::write(file, text);
    }
    crate::probe::list_workspace_at_once(&crate::window::app(), &folder);
    crate::app::open_project(&crate::window::app(), mtm, folder.clone());
    let canonical = folder.canonicalize().unwrap_or(folder);
    check(
        "an opened folder gets its window",
        window::open_projects(&crate::window::app()).contains(&canonical),
        format!("{:?}", window::open_projects(&crate::window::app())),
    );
    if !crate::probe::open_windows()
        .iter()
        .any(|w| w.folder().project().as_ref() == Some(&canonical))
    {
        give_up("probe", "the opened folder has its window");
        return;
    }
    // The question waits until the window shows, which AppKit may report only after this call.
    let asking = canonical.clone();
    helpers::wait_until(
        move || window::for_project(&asking).is_some_and(|c| crate::probe::has_sheet(&c)),
        move |asked| {
            check("an untrusted folder asks for trust", asked, "");
            clicks_pass_through(mtm);
            let probe = canonical.clone();
            helpers::wait_until(
                move || window::for_project(&probe).is_some_and(|c| crate::probe::tree_rows(&c) > 0),
                move |_| probe_ignored(canonical),
            );
        },
    );
}

/// The login shell's environment, the probe's last step.
fn probe_environment() {
    std::thread::spawn(|| {
        let path = crate::environment::wait(Duration::from_secs(15)).and_then(|env| {
            env.iter()
                .find(|(name, _)| name == "PATH")
                .map(|(_, value)| value.clone())
        });
        main_soon(move || {
            check(
                "the login shell's environment arrives",
                path.as_ref().is_some_and(|p| p.contains("/usr/bin")),
                path.unwrap_or_default(),
            );
            finish("probe");
        });
    });
}

const MARKDOWN: &str = "# Notes\n\nA paragraph with **bold** text, `code` and a [link](https://example.org), long \
                        enough to run past the right edge of the window if the editor did not wrap its lines for \
                        prose like this one does.\n\n- [ ] a task with *emphasis*\n\n> A quote\n\n| a | b |\n\
                        |---|---|\n| 1 | 2 |\n\n```rust\nfn main() { let s = \"text\"; }\n```\n";

/// A Markdown file in a trusted folder of its own, opened in splat's source colours.
pub(super) fn probe_markdown() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let root = helpers::make_project("markdown-project", &[("NOTES.md", MARKDOWN)])
        .unwrap_or_else(|_| helpers::root("markdown-project"));
    let file = root.join("NOTES.md");
    crate::trust::trust(&root);
    crate::app::open_project(&crate::window::app(), mtm, root.clone());
    helpers::wait_for_editor(&root.clone(), &file, move |editor| {
        let styled = move || {
            editor.as_ref().is_some_and(|editor| {
                let heading = MARKDOWN
                    .find("Notes")
                    .map(|byte| MARKDOWN[..byte].encode_utf16().count());
                heading
                    .and_then(|i| ide_ui_editor::probe::styled_at(editor, i))
                    .is_some_and(|(_, bold)| bold)
            })
        };
        helpers::wait_until(styled, move |_| probe_markdown_shown(&root));
    });
}

/// The opened Markdown file: its heading set off from its text, and its long lines wrapped.
fn probe_markdown_shown(root: &std::path::Path) {
    let controller = crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_deref() == Some(root));
    let editor = controller.as_ref().and_then(|c| editor_in(c, &root.join("NOTES.md")));
    let (Some(controller), Some(editor)) = (controller, editor) else {
        check("a Markdown file opens in an editor", false, "");
        return probe_environment();
    };
    let at = |needle: &str| {
        MARKDOWN
            .find(needle)
            .map(|byte| MARKDOWN[..byte].encode_utf16().count())
    };
    let heading = at("Notes").and_then(|i| ide_ui_editor::probe::styled_at(&editor, i));
    let body = at("paragraph").and_then(|i| ide_ui_editor::probe::styled_at(&editor, i));
    check(
        "a Markdown heading is bold and coloured apart from the text",
        matches!((heading, body), (Some((h, true)), Some((b, false))) if h != b),
        format!("{heading:?} / {body:?}"),
    );
    check(
        "Markdown wraps its long lines",
        ide_ui_editor::probe::wraps(&editor),
        "",
    );
    let file = root.join("NOTES.md");
    let shown = controller.clone();
    let rendered = move || {
        ide_ui_preview::probe::text(app().previews(), &file).is_some_and(|(text, _)| text.contains("fn main()"))
            && helpers::tab(&shown, "NOTES.md")
                .and_then(|id| crate::probe::format_bar_title(&shown, id))
                .is_some_and(|title| title == "NOTES.md")
    };
    helpers::wait_until(rendered, move |ok| {
        check("the preview beside it shows the whole file", ok, "");
        if let Some(window) = controller.window() {
            snapshot(&window, "probe-markdown");
        }
        probe_environment();
    });
}
