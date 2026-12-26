//! The header of the files panel, part of the `search` scenario: its folder name, a new file and a new folder in the
//! selected folder, each named in the question the context menu's "Neu" asks too, a file that cannot
//! go to the Trash, and folding every folder.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use objc2::MainThreadMarker;
use objc2::runtime::Sel;
use objc2_app_kit::{NSAlertFirstButtonReturn, NSTextField, NSView};

use super::helpers::{answer_alert, editor_in, wait_until, when_alert_shows};
use super::{check, snapshot};
use crate::util::{main_on_run_loop, ns};
use crate::window::{self, WindowController};

fn controller(root: &Path) -> Option<objc2::rc::Retained<WindowController>> {
    window::for_project(root)
}

/// Types `name` into the question for a name as soon as it shows and confirms it.
fn answer_name(name: &'static str) {
    when_alert_shows(None, move |alert| {
        if let Some(field) = alert.contentView().and_then(|content| editable_field(&content)) {
            field.setStringValue(&ns(name));
        }
        answer_alert(NSAlertFirstButtonReturn);
    });
}

fn editable_field(view: &NSView) -> Option<objc2::rc::Retained<NSTextField>> {
    if let Some(field) = view.downcast_ref::<NSTextField>()
        && field.isEditable()
    {
        return Some(objc2::Message::retain(field));
    }
    view.subviews().iter().find_map(|child| editable_field(&child))
}

/// Presses the header button with `action`, from the run loop, where its question can run; whether it is there.
fn press(root: &Path, action: Sel) -> bool {
    let there = controller(root)
        .and_then(|c| crate::probe::files_header_button(&c, action))
        .is_some();
    let root = root.to_path_buf();
    main_on_run_loop(move || {
        if let Some(button) = controller(&root).and_then(|c| crate::probe::files_header_button(&c, action)) {
            // SAFETY: A click with no sender, which the tree's action takes.
            unsafe { button.performClick(None) };
        }
    });
    there
}

/// Once the tree shows the folder, opens `src`.
pub(crate) fn run(root: PathBuf, then: fn(PathBuf)) {
    no_folder();
    let probe = root.clone();
    wait_until(
        move || controller(&probe).is_some_and(|c| crate::probe::tree_rows(&c) > 0),
        move |_| {
            title_row(&root, false);
            let rows = controller(&root).map_or(0, |c| crate::probe::tree_rows(&c));
            if let Some(controller) = controller(&root) {
                crate::probe::click_in_tree(&controller, &root.join("src"), true);
            }
            let probe = root.clone();
            wait_until(
                move || controller(&probe).is_some_and(|c| crate::probe::tree_rows(&c) > rows),
                move |_| new_file(root, then),
            );
        },
    );
}

/// A window without a folder shows the same in every panel, the way to open one, and no title row.
fn no_folder() {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let controller = WindowController::open_new(&crate::window::app(), mtm, None);
    let seen: Vec<Option<(bool, Vec<String>)>> = window::Panel::ALL
        .into_iter()
        .map(|panel| {
            controller.sidebar().activate_panel(panel);
            crate::probe::panel_seen(&controller)
        })
        .collect();
    let first = seen.first().cloned().flatten();
    check(
        "without a folder every panel shows the same, without a title, and offers to open a folder",
        first.as_ref().is_some_and(|(title, texts)| {
            !title
                && texts.iter().any(|text| text == splat_i18n::t("Ordner öffnen …"))
                && !texts.iter().any(|text| text == splat_i18n::t("In Vorbereitung"))
        }) && seen.iter().all(|panel| *panel == seen[0]),
        format!("{seen:?}"),
    );
    controller.sidebar().activate_panel(window::Panel::Agents);
    if let Some(window) = controller.window() {
        snapshot(&window, "no-folder");
        window.performClose(None);
    }
}

/// "Dateien: <folder>" with the buttons on its line, the tree right below; checked again once a file opened, which
/// moves the sidebar into the file's window tab.
fn title_row(root: &Path, after_open: bool) {
    let folder = root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let row = controller(root).and_then(|c| crate::probe::panel_title_row(&c));
    let Some((title, row)) = row else {
        return check(
            "the files panel's title names the folder, its buttons on the same line",
            false,
            "no panel",
        );
    };
    let gap = (row.title_middle - row.page_top).abs();
    if !after_open {
        check(
            "the files panel's title names the folder, its buttons on the same line",
            title == splat_i18n::tf("Dateien: {}", &[&folder])
                && (row.title_middle - row.buttons_middle).abs() < 3.0
                && gap < 20.0,
            format!(
                "{title:?}, title at {:.1}, buttons at {:.1}, tree {gap:.1} pt below",
                row.title_middle, row.buttons_middle
            ),
        );
    }
    let name = if after_open {
        "with a file open, the files panel's buttons still sit at the row's right end"
    } else {
        "the files panel's buttons sit at the row's right end, apart from the title"
    };
    check(
        name,
        row.width - row.buttons_end < 10.0 && row.buttons_start - row.text_end > 20.0,
        format!(
            "title ends at {:.1}, buttons from {:.1} to {:.1} of {:.1}",
            row.text_end, row.buttons_start, row.buttons_end, row.width
        ),
    );
}

/// A new file goes into the selected folder.
fn new_file(root: PathBuf, then: fn(PathBuf)) {
    let Some(controller) = controller(&root) else {
        return then(root);
    };
    crate::probe::select_in_tree(&controller, &root.join("src"));
    let pressed = press(&root, objc2::sel!(ideTreeNewFile:));
    answer_name("added.rs");
    let file = root.join("src/added.rs");
    wait_until(
        move || file.is_file(),
        move |ok| {
            check(
                "the header's new file goes into the selected folder and opens",
                pressed && ok && opened(&root, "src/added.rs"),
                "",
            );
            title_row(&root, true);
            if let Some(window) = controller_window(&root) {
                snapshot(&window, "files-header");
            }
            folder(root, then);
        },
    );
}

fn controller_window(root: &Path) -> Option<objc2::rc::Retained<objc2_app_kit::NSWindow>> {
    controller(root).and_then(|c| c.window())
}

fn opened(root: &Path, relative: &str) -> bool {
    controller(root).is_some_and(|c| editor_in(&c, &root.join(relative)).is_some())
}

/// Without a selection, a new folder goes into the root.
fn folder(root: PathBuf, then: fn(PathBuf)) {
    if let Some(view) = controller(&root).and_then(|c| crate::probe::file_tree_outline(&c)) {
        // SAFETY: Deselecting takes no sender.
        unsafe { view.deselectAll(None) };
    }
    let pressed = press(&root, objc2::sel!(ideTreeNewFolder:));
    answer_name("made");
    let made = root.join("made");
    wait_until(
        move || made.is_dir(),
        move |ok| {
            check(
                "the header's new folder goes into the root without a selection",
                pressed && ok,
                "",
            );
            trash_refused(root, then);
        },
    );
}

/// A file in a folder nobody may write to does not go to the Trash, and a warning says so with its name.
fn trash_refused(root: PathBuf, then: fn(PathBuf)) {
    let folder = root.join("made");
    let file = folder.join("kept.txt");
    let locked = std::fs::write(&file, "kept\n").and_then(|()| set_mode(&folder, 0o555));
    let warned = Rc::new(RefCell::new(Vec::new()));
    let texts = Rc::clone(&warned);
    let asking = when_alert_shows(None, move |_| {
        texts.replace(super::helpers::alert_texts());
        answer_alert(NSAlertFirstButtonReturn);
    });
    let (at, path) = (root.clone(), file.clone());
    super::helpers::next_turn(move || {
        let offered = controller(&at).is_some_and(|c| ide_ui_files::probe::trash(c.context().files(), &*c, &path));
        let unlocked = set_mode(&folder, 0o755);
        let told = Rc::clone(&warned);
        let answered = move || !told.borrow().is_empty() && super::helpers::no_alert();
        wait_until(answered, move |_| {
            asking.stop();
            let texts = warned.take();
            check(
                "a file that cannot go to the Trash stays, and a warning names it",
                offered
                    && locked.is_ok()
                    && unlocked.is_ok()
                    && file.is_file()
                    && texts.iter().any(|t| t.contains("kept.txt")),
                format!("{locked:?}, {unlocked:?}, warned {texts:?}"),
            );
            let _ = std::fs::remove_file(&file);
            collapse(root, then);
        });
    });
}

fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    std::fs::set_permissions(path, std::os::unix::fs::PermissionsExt::from_mode(mode))
}

/// "Alle einklappen" leaves only the root's entries.
fn collapse(root: PathBuf, then: fn(PathBuf)) {
    let Some(controller) = controller(&root) else {
        return then(root);
    };
    let before = crate::probe::tree_rows(&controller);
    let pressed = crate::probe::files_header_button(&controller, objc2::sel!(ideTreeCollapseAll:))
        .map(|button| {
            // SAFETY: A click with no sender, which the tree's action takes.
            unsafe { button.performClick(None) }
        })
        .is_some();
    let after = crate::probe::tree_rows(&controller);
    let top = std::fs::read_dir(&root).map_or(0, |entries| entries.count());
    check(
        "the header folds every folder",
        pressed && after < before && usize::try_from(after).is_ok_and(|a| a <= top),
        format!("{before} rows, then {after}; {top} entries at the top"),
    );
    // The search scenario measures the folded rows later, behind the search panel, where they no longer lay out.
    let probe = root.clone();
    wait_until(move || first_row_laid_out(&probe), move |_| then(root));
}

fn first_row_laid_out(root: &Path) -> bool {
    controller(root)
        .and_then(|c| crate::probe::file_tree_outline(&c))
        .and_then(|outline| outline.viewAtColumn_row_makeIfNecessary(0, 0, false))
        .is_some_and(|cell| cell.frame().size.width > 0.0)
}
