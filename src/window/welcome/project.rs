//! The welcome page of a workspace with a folder: the project's name, place and state, the steps that start work in
//! it, and what there is to continue.

use std::path::Path;

use ide_ui_common::style::{self, space};
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSCellImagePosition, NSColor, NSFont, NSFontWeightSemibold, NSGridCellPlacement,
    NSGridView, NSLayoutAttribute, NSLayoutPriorityDefaultHigh, NSLineBreakMode, NSScrollView, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSArray;
use splat_i18n::{t, tf};

use super::super::WindowController;
use super::{find, mark, resume};
use crate::util::{activate, auto_layout, borderless_button, label, ns, pin_edges};

/// The width of the page's column, which a narrower window shrinks.
const CONTENT: f64 = 560.0;

/// The room above the project's name.
const TOP: f64 = space::GROUP * 2.0;

/// Fills `view` with the start page of the workspace on the folder `root`.
pub(super) fn fill(controller: &WindowController, view: &NSView, root: &Path) {
    let mtm = controller.mtm();
    let column = stack(mtm, NSUserInterfaceLayoutOrientation::Vertical, space::L);
    let head = head(controller, root);
    column.addArrangedSubview(&head);
    column.setCustomSpacing_afterView(space::GROUP, &head);
    let starts = starts(controller);
    column.addArrangedSubview(&starts);
    column.setCustomSpacing_afterView(space::GROUP, &starts);
    column.addArrangedSubview(&resume::section(controller));
    place(view, &column);
    show_status(controller, view);
}

fn stack(mtm: MainThreadMarker, orientation: NSUserInterfaceLayoutOrientation, spacing: f64) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(orientation);
    stack.setAlignment(match orientation {
        NSUserInterfaceLayoutOrientation::Vertical => NSLayoutAttribute::Leading,
        _ => NSLayoutAttribute::FirstBaseline,
    });
    stack.setSpacing(spacing);
    stack
}

/// The workspace's name, as its title bar has it, and where its folder is.
fn name_and_place(controller: &WindowController, root: &Path) -> (String, String) {
    let name = crate::window::workspaces::name_of(controller);
    match crate::window::remote_of(controller) {
        Some(remote) => (
            name.unwrap_or_else(|| remote.target().folder_name()),
            remote.place(None),
        ),
        None => (
            name.unwrap_or_else(|| super::super::folder::folder_name(root)),
            crate::app::display_path(root),
        ),
    }
}

/// Names the workspace anew on the page in `view`, as after the user renamed it.
pub(super) fn show_name(controller: &WindowController, view: &NSView) {
    let (Some(root), Some(title)) = (
        controller.project(),
        find(view, "welcome.title").and_then(|v| v.downcast::<NSTextField>().ok()),
    ) else {
        return;
    };
    title.setStringValue(&ns(&name_and_place(controller, &root).0));
}

/// The project's name, its place and the status line, which `show_status` fills.
fn head(controller: &WindowController, root: &Path) -> Retained<NSStackView> {
    let mtm = controller.mtm();
    let (name, place) = name_and_place(controller, root);
    let head = stack(mtm, NSUserInterfaceLayoutOrientation::Vertical, space::XS);
    let title = label(mtm, &name);
    title.setFont(Some(&NSFont::systemFontOfSize_weight(
        style::DISPLAY,
        crate::util::constant!(NSFontWeightSemibold),
    )));
    title.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    mark(&title, "welcome.title");
    let path = secondary(mtm, &place);
    path.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    mark(&path, "welcome.path");
    let status = secondary(mtm, "");
    status.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    status.setHidden(true);
    mark(&status, "welcome.status");
    for view in [&title, &path, &status] {
        head.addArrangedSubview(view);
    }
    head
}

/// A label in the secondary colour.
pub(super) fn secondary(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let label = label(mtm, text);
    label.setTextColor(Some(&NSColor::secondaryLabelColor()));
    label
}

/// A section's heading.
pub(super) fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let heading = label(mtm, text);
    heading.setFont(Some(&NSFont::boldSystemFontOfSize(style::HEADING)));
    heading
}

/// The steps that start work, two by two; a new agent tab is the page's primary action.
fn starts(controller: &WindowController) -> Retained<NSStackView> {
    let mtm = controller.mtm();
    let section = stack(mtm, NSUserInterfaceLayoutOrientation::Vertical, space::M);
    section.addArrangedSubview(&heading(mtm, t("Loslegen")));
    let buttons = [
        (t("Neuer AI-Thread"), "sparkles", sel!(ideWelcomeNewAgent:)),
        (t("Neues Terminal"), "terminal", sel!(ideNewTerminal:)),
        (t("Schnell öffnen …"), "magnifyingglass", sel!(ideQuickOpen:)),
        (t("Neuer Auftrag …"), "list.bullet.clipboard", sel!(ideWelcomeNewOrder:)),
    ]
    .into_iter()
    .enumerate()
    .map(|(index, (title, symbol, action))| start_button(controller, index, title, symbol, action))
    .collect::<Vec<_>>();
    if let Some(primary) = buttons.first() {
        primary.setKeyEquivalent(&ns("\r"));
    }
    let grid = NSGridView::gridViewWithNumberOfColumns_rows(2, 0, mtm);
    grid.setRowSpacing(space::M);
    grid.setColumnSpacing(space::M);
    grid.setXPlacement(NSGridCellPlacement::Fill);
    for pair in buttons.chunks(2) {
        let views: Vec<&NSView> = pair.iter().map(|button| -> &NSView { button }).collect();
        grid.addRowWithViews(&NSArray::from_slice(&views));
    }
    section.addArrangedSubview(&grid);
    section
}

fn start_button(
    controller: &WindowController,
    index: usize,
    title: &str,
    symbol: &str,
    action: Sel,
) -> Retained<NSButton> {
    let button = borderless_button(controller.mtm(), title, Some(controller), action);
    button.setBordered(true);
    button.setBezelStyle(NSBezelStyle::Push);
    button.setImage(crate::util::symbol(symbol, title).as_deref());
    button.setImagePosition(NSCellImagePosition::ImageLeading);
    mark(&button, &format!("welcome.start.{index}"));
    button
}

/// Puts `column` into `view` in a scroll view, from the top, centred up to its width.
fn place(view: &NSView, column: &NSStackView) {
    let mtm = view.mtm();
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setDrawsBackground(false);
    let document = ide_ui_common::util::flipped(mtm);
    document.addSubview(column);
    scroll.setDocumentView(Some(&document));
    view.addSubview(&scroll);
    auto_layout(&[&document, column]);
    pin_edges(&scroll, view);
    let clip = scroll.contentView();
    let width = column.widthAnchor().constraintEqualToConstant(CONTENT);
    width.setPriority(NSLayoutPriorityDefaultHigh);
    activate([
        document.topAnchor().constraintEqualToAnchor(&clip.topAnchor()),
        document.leadingAnchor().constraintEqualToAnchor(&clip.leadingAnchor()),
        document.widthAnchor().constraintEqualToAnchor(&clip.widthAnchor()),
        column
            .topAnchor()
            .constraintEqualToAnchor_constant(&document.topAnchor(), TOP),
        column
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&document.bottomAnchor(), -space::GROUP),
        column
            .centerXAnchor()
            .constraintEqualToAnchor(&document.centerXAnchor()),
        column
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&document.leadingAnchor(), space::GROUP),
        width,
    ]);
}

/// Fills the status line of the page in `view` with what the Git and the CI panel of the window read last; it hides
/// while they read nothing.
pub(super) fn show_status(controller: &WindowController, view: &NSView) {
    let Some(status) = find(view, "welcome.status").and_then(|v| v.downcast::<NSTextField>().ok()) else {
        return;
    };
    let text = status_text(controller);
    status.setStringValue(&ns(&text));
    status.setHidden(text.is_empty());
}

/// The branch, the number of changed files, the distance to the upstream and the state of CI, as far as known.
fn status_text(controller: &WindowController) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(git) = ide_ui_git::summary(controller.context().git(), controller) {
        if let Some(branch) = &git.branch {
            parts.push(tf("Branch {}", &[branch]));
        }
        parts.push(match git.changed {
            0 => t("Keine Änderungen").to_string(),
            1 => t("1 geänderte Datei").to_string(),
            n => tf("{} geänderte Dateien", &[&n.to_string()]),
        });
        if let Some((ahead, behind)) = git.ahead_behind.filter(|(ahead, behind)| ahead + behind > 0) {
            parts.push(tf(
                "{} Commits voraus, {} zurück",
                &[&ahead.to_string(), &behind.to_string()],
            ));
        }
    }
    if let Some((_, word)) = crate::ci_panel::head_state(controller) {
        parts.push(tf("CI: {}", &[word]));
    }
    parts.join(" · ")
}
