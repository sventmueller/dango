//! The step of the `panels` scenario for the text sizes from the settings: an open window follows the interface size
//! at once, its folder tree, activity bar and tab title in proportion, and its editor the editor's size; the defaults
//! give it back as it was.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ide_core::settings::{Settings, keys};
use ide_ui_common::ui_size;
use objc2::MainThreadOnly;
use objc2_app_kit::{
    NSApplication, NSButton, NSCellImagePosition, NSFont, NSFontAttributeName, NSPanel, NSTextField, NSView,
};

use super::{check, helpers};
use crate::selftest::helpers::editor_in;
use crate::window::{Panel, WindowController};

/// The interface size the step sets.
const LARGE: f64 = 18.0;
/// The editor's size the step sets.
const EDITOR: f64 = 20.0;

/// What the step measures of the window.
#[derive(Clone, Copy, Debug)]
struct Seen {
    row: f64,
    sidebar: f64,
    title: f64,
    editor: f64,
    /// The smallest and the largest text in the editor's status bar.
    status: (f64, f64),
}

fn seen(controller: &WindowController, file: &Path) -> Seen {
    let points = editor_in(controller, file)
        .map(|view| ide_ui_lsp::probe::status::text_points(&*view))
        .unwrap_or_default();
    Seen {
        status: (
            points.iter().copied().fold(f64::INFINITY, f64::min),
            points.iter().copied().fold(0.0, f64::max),
        ),
        row: crate::probe::file_tree_outline(controller).map_or(0.0, |outline| outline.rowHeight()),
        sidebar: crate::probe::inspect(controller).sidebar_width,
        title: crate::probe::tab_title_points(controller),
        editor: editor_in(controller, file).map_or(0.0, |view| view.font_size()),
    }
}

/// The size of every text shown in `controller`'s window, its panels and Open Quickly, by the text and where it stands.
fn texts(controller: &WindowController) -> BTreeMap<(String, String), f64> {
    let mut found = BTreeMap::new();
    let mut add = |place: &str, view: &NSView| collect(place, view, &mut found);
    if let Some(content) = controller.window().and_then(|window| window.contentView()) {
        add("window", &content);
    }
    for panel in Panel::ALL {
        controller.sidebar().activate_panel(panel);
        if let Some(page) = crate::probe::panel_page(controller, panel) {
            add(&format!("{panel:?}"), &page);
        }
    }
    controller.sidebar().activate_panel(Panel::Files);
    crate::probe::quick_open_with(controller, "a");
    for window in &NSApplication::sharedApplication(controller.mtm()).windows() {
        if window.isVisible()
            && window.downcast_ref::<NSPanel>().is_some()
            && let Some(content) = window.contentView()
        {
            add("panel", &content);
        }
    }
    crate::probe::close_quick_open(controller);
    found
}

/// Adds the texts `view` shows. The page of a panel that showed once stays in the window hidden, where its text would
/// take the place of one with the same words that does show.
fn collect(place: &str, view: &NSView, found: &mut BTreeMap<(String, String), f64>) {
    if let Some(button) = view.downcast_ref::<NSButton>() {
        // The text field AppKit draws a title with carries a font the title does not show, so it is not looked at.
        if button.imagePosition() != NSCellImagePosition::ImageOnly
            && let Some(points) = title_points(button)
        {
            found.insert((place.to_owned(), button.title().to_string()), points);
        }
        return;
    }
    if let Some(field) = view.downcast_ref::<NSTextField>()
        && let Some(font) = field.font()
        && !field.stringValue().is_empty()
    {
        found.insert((place.to_owned(), field.stringValue().to_string()), font.pointSize());
    }
    for child in view.subviews().iter().filter(|child| !child.isHidden()) {
        collect(place, &child, found);
    }
}

/// The size `button` shows its title at, which an attributed title sets itself.
fn title_points(button: &NSButton) -> Option<f64> {
    let title = button.attributedTitle();
    if title.length() == 0 {
        return None;
    }
    // SAFETY: The first character exists, and a null range asks for no range back.
    let font = unsafe { title.attribute_atIndex_effectiveRange(NSFontAttributeName, 0, std::ptr::null_mut()) };
    let font = font
        .and_then(|font| font.downcast::<NSFont>().ok())
        .or_else(|| button.font());
    font.map(|font| font.pointSize())
}

fn window_of(root: &Path) -> Option<objc2::rc::Retained<WindowController>> {
    crate::probe::open_windows()
        .into_iter()
        .find(|w| w.folder().project().as_deref() == Some(root))
}

/// Sets both sizes as the settings window does, and has the app take them as a change of the settings file would.
fn store(interface: f64, editor: f64) {
    let stored = Settings::load_user()
        .set(&ide_ui_common::ui_size::INTERFACE_FONT_SIZE, &interface)
        .and_then(|()| Settings::load_user().set(&keys::FONT_SIZE, &editor));
    if let Err(error) = stored {
        crate::diag::report("setting the text sizes for the self-test", error);
    }
    let names = [
        ide_ui_common::ui_size::INTERFACE_FONT_SIZE.declared().name.to_string(),
        keys::FONT_SIZE.declared().name.to_string(),
    ];
    crate::host::editor_settings_changed(&crate::window::app(), &names);
    crate::app::interface_size_changed(&names);
}

/// Runs the step in the window of `root` with `file` open in front, then `then`.
pub(super) fn run(root: PathBuf, file: PathBuf, then: impl FnOnce(PathBuf) + 'static) {
    let Some(controller) = window_of(&root) else {
        return then(root);
    };
    let before = seen(&controller, &file);
    let texts_before = texts(&controller);
    let editor_before = Settings::load_user().get(&keys::FONT_SIZE);
    store(LARGE, EDITOR);
    drawn(&root.clone(), move || {
        every_text_grew(&root, &texts_before);
        larger(root, file, before, editor_before, then)
    });
}

/// Runs `then` once the window of `root` laid itself out and drew in the sizes just set.
fn drawn(root: &Path, then: impl FnOnce() + 'static) {
    match window_of(root).and_then(|controller| controller.window()) {
        Some(window) => helpers::wait_drawn(&window, then),
        None => then(),
    }
}

fn every_text_grew(root: &Path, before: &BTreeMap<(String, String), f64>) {
    let Some(controller) = window_of(root) else {
        return helpers::gone();
    };
    let after = texts(&controller);
    let factor = LARGE / ui_size::DEFAULT;
    let compared: Vec<_> = before
        .iter()
        .filter_map(|(text, small)| Some((text, *small, *after.get(text)?)))
        .collect();
    let wrong: Vec<String> = compared
        .iter()
        .filter(|(_, small, large)| (large - small * factor).abs() > 0.5)
        .map(|((place, text), small, large)| format!("{place} \"{text}\" {small} → {large}"))
        .collect();
    check(
        "every text of the window, its panels and Open Quickly grows by the same factor",
        compared.len() > 10 && wrong.is_empty(),
        format!("{} compared; {}", compared.len(), wrong.join("; ")),
    );
}

fn larger(root: PathBuf, file: PathBuf, before: Seen, editor_before: f64, then: impl FnOnce(PathBuf) + 'static) {
    let Some(controller) = window_of(&root) else {
        return then(root);
    };
    let large = seen(&controller, &file);
    if let Some(front) = controller.window() {
        super::snapshot(&front, "panels-large-text");
    }
    let factor = LARGE / ui_size::DEFAULT;
    let wider = crate::probe::ACTIVITY_WIDTH * (factor - 1.0);
    check(
        "a larger interface size reaches the open window's folder tree, activity bar and tab title at once",
        (large.row - before.row * factor).abs() < 0.5
            && (large.title - before.title * factor).abs() < 0.5
            && (large.sidebar - before.sidebar - wider).abs() < 2.0,
        format!("{before:?} → {large:?}"),
    );
    let wanted = ide_ui_common::style::SMALL * factor;
    check(
        "a larger interface size reaches every entry of the status bar",
        (large.status.0 - wanted).abs() < 0.1 && (large.status.1 - wanted).abs() < 0.1,
        format!("{:?} → {:?}, wanted {wanted:.1}", before.status, large.status),
    );
    check(
        "a larger editor size reaches the open editor at once",
        (large.editor - EDITOR).abs() < f64::EPSILON,
        format!("{} → {}", before.editor, large.editor),
    );
    store(ui_size::DEFAULT, editor_before);
    drawn(&root.clone(), move || back(root, file, before, then));
}

fn back(root: PathBuf, file: PathBuf, before: Seen, then: impl FnOnce(PathBuf) + 'static) {
    if let Some(controller) = window_of(&root) {
        let after = seen(&controller, &file);
        check(
            "the default sizes give the window back as it was",
            (after.row - before.row).abs() < 0.01
                && (after.title - before.title).abs() < 0.01
                && (after.sidebar - before.sidebar).abs() < 1.0
                && (after.editor - before.editor).abs() < f64::EPSILON,
            format!("{before:?} → {after:?}"),
        );
    }
    then(root);
}
