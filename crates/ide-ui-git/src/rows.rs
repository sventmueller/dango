//! The rows of the Git list: section headers with their "all" buttons, files with status letters and buttons that show
//! on hover; and the list itself, which lines its rows up as VS Code does and takes keyboard commands. The graph's
//! rows are in `history`.

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, Sel};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCustomAction, NSButton, NSColor, NSEvent, NSEventModifierFlags, NSFont,
    NSLineBreakMode, NSOutlineView, NSStackView, NSTableCellView, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::hover::HoverCell;
use super::model::{FileRow, Mark, RowKey, Section};
use super::panel::{GitPanel, with_panel};
use ide_ui_common::ui_size::{font_like, scaled, system};
use ide_ui_common::util::{activate, center_y, label, ns, symbol_button};

const SECTION_HEIGHT: f64 = 26.0;
/// The height of a worktree's row, whose text has two lines.
const TREE_HEIGHT: f64 = 36.0;
const ACTION_POINTS: f64 = 12.0;

/// Return and the Return of the number block.
const RETURN_KEYS: [u16; 2] = [36, 76];
const SPACE_KEY: u16 = 49;
const DELETE_KEY: u16 = 51;

pub(crate) fn height(key: Option<&RowKey>) -> f64 {
    scaled(match key {
        Some(RowKey::Section(_)) => SECTION_HEIGHT,
        Some(RowKey::Worktree(_)) => TREE_HEIGHT,
        _ => ide_ui_common::style::ROW_HEIGHT,
    })
}

/// How far AppKit's source list sets its disclosure triangles in past the panel's title.
const OUTDENT: f64 = 5.5;

define_class!(
    // SAFETY: NSOutlineView has no subclassing requirements and `GitOutlineView` does not implement Drop.
    /// Return shows the diff, Space stages or unstages, ⌘⌫ discards.
    #[unsafe(super(NSOutlineView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEGitOutlineView"]
    pub(crate) struct GitOutlineView;

    unsafe impl NSObjectProtocol for GitOutlineView {}

    impl GitOutlineView {
        /// The disclosure triangle where the panel's title begins, not in the source list's margin; a row below a
        /// section has its triangle where the section has its own, and a commit has none, as its dot is there.
        /// AppKit makes no disclosure button, whose observers would keep it for good; the row's own chevron stands
        /// where it would be.
        #[unsafe(method(frameOfOutlineCellAtRow:))]
        fn no_outline_cell(&self, _row: isize) -> NSRect {
            NSRect::ZERO
        }

        #[unsafe(method(didAddRowView:forRow:))]
        fn did_add_row_view(&self, row_view: &objc2_app_kit::NSTableRowView, row: isize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), didAddRowView: row_view, forRow: row] };
            ide_ui_common::util::guarded((), || {
                // SAFETY: This class's own method, with its signature.
                let frame: NSRect = unsafe { msg_send![self, ideDisclosureFrameAtRow: row] };
                ide_ui_common::panel::chevron::place(self, row_view, frame);
            });
        }

        #[unsafe(method(ideDisclosureFrameAtRow:))]
        fn outline_cell_frame(&self, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfOutlineCellAtRow: row] };
            ide_ui_common::util::guarded(frame, || {
                let frame = ide_ui_common::panel::outdent(self, frame, OUTDENT, false);
                match self.key_at(row) {
                    Some(RowKey::Commit(_)) => NSRect::ZERO,
                    _ if self.levelForRow(row) > 0 => self.toward_leading(frame, false),
                    _ => frame,
                }
            })
        }

        /// The rows moved along with the triangles: a section's files begin where its triangle does, the graph's
        /// rows below the section's triangle.
        #[unsafe(method(frameOfCellAtColumn:row:))]
        fn cell_frame(&self, column: isize, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfCellAtColumn: column, row: row] };
            if column != 0 {
                return frame;
            }
            ide_ui_common::util::guarded(frame, || self.placed_cell(frame, row))
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = guarded_key(self, event);
            if !handled {
                // SAFETY: The superclass's implementation, with this method's signature.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

fn guarded_key(view: &GitOutlineView, event: &NSEvent) -> bool {
    ide_ui_common::util::guarded(false, || {
        let Some(panel) = view.panel() else { return false };
        let code = event.keyCode();
        let command = event.modifierFlags().contains(NSEventModifierFlags::Command);
        if RETURN_KEYS.contains(&code) {
            panel.list().activate(&panel, view.selectedRow());
        } else if code == SPACE_KEY {
            panel.toggle_stage(panel.selected_keys());
        } else if code == DELETE_KEY && command {
            panel.discard(panel.selected_keys());
        } else {
            return false;
        }
        true
    })
}

impl GitOutlineView {
    pub(crate) fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<GitOutlineView> {
        // SAFETY: NSOutlineView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![GitOutlineView::alloc(mtm), initWithFrame: frame] }
    }

    /// The first column's cell `frame` of `row` moved along with the triangles.
    fn placed_cell(&self, frame: NSRect, row: isize) -> NSRect {
        let frame = ide_ui_common::panel::outdent(self, frame, OUTDENT, true);
        let frame = if self.levelForRow(row) <= 0 {
            frame
        } else {
            match self.key_at(row) {
                Some(RowKey::Commit(_) | RowKey::CommitFile(..) | RowKey::More) => self.under_chevron(frame, row),
                Some(RowKey::File(..) | RowKey::Rest(_)) => self.flush_with_chevron(frame, row),
                _ => self.toward_leading(frame, true),
            }
        };
        self.far_edge_at_margin(frame)
    }

    fn key_at(&self, row: isize) -> Option<RowKey> {
        self.itemAtRow(row).and_then(|item| super::panel::key_of(&item))
    }

    /// `frame` moved one level toward the leading edge; a cell keeps its far edge.
    fn toward_leading(&self, frame: NSRect, cell: bool) -> NSRect {
        let by = self.indentationPerLevel();
        let rtl = self.userInterfaceLayoutDirection() == objc2_app_kit::NSUserInterfaceLayoutDirection::RightToLeft;
        let x = match (rtl, cell) {
            (false, _) => (frame.origin.x - by).max(0.0),
            (true, false) => frame.origin.x + by,
            (true, true) => frame.origin.x,
        };
        let width = if cell { frame.size.width + by } else { frame.size.width };
        NSRect::new(NSPoint::new(x, frame.origin.y), NSSize::new(width, frame.size.height))
    }

    /// `frame` ending at the panel's margin, so that counts and status letters line up with the message box above.
    fn far_edge_at_margin(&self, frame: NSRect) -> NSRect {
        let width = self.bounds().size.width;
        let rtl = self.userInterfaceLayoutDirection() == objc2_app_kit::NSUserInterfaceLayoutDirection::RightToLeft;
        let (left, right) = if rtl {
            (super::ui::MARGIN, frame.origin.x + frame.size.width)
        } else {
            (frame.origin.x, width - super::ui::MARGIN)
        };
        NSRect::new(
            NSPoint::new(left, frame.origin.y),
            NSSize::new((right - left).max(0.0), frame.size.height),
        )
    }

    /// The chevron of the section that holds `row`, if it shows one.
    fn section_chevron(&self, row: isize) -> Option<NSRect> {
        let mut item = self.itemAtRow(row)?;
        // SAFETY: The items come from this outline view, which knows them.
        let section = unsafe {
            while let Some(parent) = self.parentForItem(Some(&item)) {
                item = parent;
            }
            self.rowForItem(Some(&item))
        };
        // SAFETY: This class's own method, with its signature.
        let chevron: NSRect = unsafe { msg_send![self, ideDisclosureFrameAtRow: section] };
        (chevron.size.width > 0.0).then_some(chevron)
    }

    /// The cell of a section's file at `row`, beginning at the leading edge of the section's chevron.
    fn flush_with_chevron(&self, frame: NSRect, row: isize) -> NSRect {
        let Some(chevron) = self.section_chevron(row) else {
            return self.toward_leading(frame, true);
        };
        let rtl = self.userInterfaceLayoutDirection() == objc2_app_kit::NSUserInterfaceLayoutDirection::RightToLeft;
        let (left, right) = if rtl {
            (frame.origin.x, chevron.origin.x + chevron.size.width)
        } else {
            (chevron.origin.x, frame.origin.x + frame.size.width)
        };
        NSRect::new(
            NSPoint::new(left, frame.origin.y),
            NSSize::new((right - left).max(0.0), frame.size.height),
        )
    }

    /// The cell of a graph row at `row`, beginning so that the first lane runs below its section's chevron.
    fn under_chevron(&self, frame: NSRect, row: isize) -> NSRect {
        let Some(chevron) = self.section_chevron(row) else {
            return frame;
        };
        let middle = chevron.origin.x + chevron.size.width / 2.0;
        let rtl = self.userInterfaceLayoutDirection() == objc2_app_kit::NSUserInterfaceLayoutDirection::RightToLeft;
        let (left, right) = if rtl {
            (frame.origin.x, middle + super::graph::lane() / 2.0)
        } else {
            (middle - super::graph::lane() / 2.0, frame.origin.x + frame.size.width)
        };
        NSRect::new(
            NSPoint::new(left, frame.origin.y),
            NSSize::new((right - left).max(0.0), frame.size.height),
        )
    }

    fn panel(&self) -> Option<Retained<GitPanel>> {
        // SAFETY: Only `ui::outline` makes this view, and it sets the panel as the data source.
        let source = unsafe { self.dataSource() }?;
        let object: Retained<AnyObject> = source.into();
        object.downcast::<GitPanel>().ok()
    }

    pub(crate) fn selected_keys(&self) -> Vec<RowKey> {
        (0..self.numberOfRows())
            .filter(|row| self.isRowSelected(*row))
            .filter_map(|row| self.itemAtRow(row))
            .filter_map(|item| super::panel::key_of(&item))
            .collect()
    }

    /// The row `row`, or the selection when `row` is part of it or none.
    pub(crate) fn keys_around(&self, row: isize) -> Vec<RowKey> {
        if row >= 0 && !self.isRowSelected(row) {
            return self.key_at(row).into_iter().collect();
        }
        self.selected_keys()
    }

    pub(crate) fn toggle(&self, item: &AnyObject) {
        // SAFETY: The item came from this outline view, which knows it.
        unsafe {
            if self.isItemExpanded(Some(item)) {
                self.collapseItem(Some(item));
            } else {
                self.expandItem(Some(item));
            }
        }
    }
}

/// The cell of the row of `key`, built anew.
pub(crate) fn cell(panel: &GitPanel, key: &RowKey) -> Option<Retained<NSView>> {
    let state = panel.read();
    let mtm = panel.mtm();
    match key {
        RowKey::Section(section) => Some(section_cell(mtm, panel, *section, state.model.len(*section))),
        RowKey::File(section, path) => {
            let row = state.model.file(*section, path)?.clone();
            drop(state);
            Some(file_cell(panel, mtm, *section, &row))
        }
        RowKey::Commit(hash) => {
            drop(state);
            super::history::commit_cell(panel, mtm, hash)
        }
        RowKey::CommitFile(hash, path) => {
            drop(state);
            super::history::commit_file_cell(panel, mtm, hash, path)
        }
        RowKey::More => {
            let lanes = state.model.last_lanes();
            drop(state);
            Some(super::history::more_cell(mtm, lanes))
        }
        #[cfg(feature = "worktrees")]
        RowKey::Worktree(path) => {
            let tree = state.model.tree(path)?.clone();
            drop(state);
            Some(panel.tree_cell(mtm, &tree))
        }
        #[cfg(feature = "worktrees")]
        RowKey::WorktreeFile(tree, file) => {
            let change = state.model.tree(tree)?.changed.iter().find(|f| f.path == *file)?.change;
            drop(state);
            Some(panel.tree_file_cell(mtm, tree, file, change))
        }
        #[cfg(not(feature = "worktrees"))]
        RowKey::Worktree(_) | RowKey::WorktreeFile(..) => None,
        RowKey::Rest(section) => Some(rest_cell(mtm, state.model.left_out(*section))),
        RowKey::Stash(hash) => {
            drop(state);
            super::stashes::entry_cell(panel, mtm, hash)
        }
        RowKey::StashFile(hash, file) => {
            drop(state);
            super::stashes::file_cell(panel, mtm, hash, file)
        }
    }
}

fn file_cell(panel: &GitPanel, mtm: MainThreadMarker, section: Section, row: &FileRow) -> Retained<NSView> {
    let cell = HoverCell::new(mtm);
    let (text, name) = file_text(mtm, row.path(), row.mark == Mark::Deleted);
    let letter = letter_label(mtm, row.mark);
    for view in [&*text as &NSView, &letter] {
        cell.addSubview(view);
        center_y(view, &cell);
    }
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&name)) };
    let gap = scaled(4.0);
    activate([
        text.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        letter.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
    ]);
    let weak = objc2::rc::Weak::from(panel);
    let build = move || Some(file_buttons(&*weak.load()?, mtm, section).into_super());
    cell.set_actions(build, &text, &letter, gap, gap);
    let described = describe(section, row);
    cell.setToolTip(Some(&ns(&described)));
    cell.setAccessibilityLabel(Some(&ns(&described)));
    let custom = file_custom_actions(panel.id(), section, row);
    cell.setAccessibilityCustomActions(Some(&NSArray::from_retained_slice(&custom)));
    cell.into_super().into_super()
}

/// The buttons a file row shows on hover.
fn file_buttons(panel: &GitPanel, mtm: MainThreadMarker, section: Section) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    stack.setSpacing(scaled(ide_ui_common::style::space::XXS));
    for (name, title, action) in file_actions(section) {
        let button: Retained<NSButton> = symbol_button(mtm, name, title, scaled(ACTION_POINTS), Some(panel), action);
        button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        stack.addArrangedSubview(&button);
    }
    stack
}

/// The file row's actions for VoiceOver, which reaches no hover buttons, on the panel `id`.
fn file_custom_actions(id: u64, section: Section, row: &FileRow) -> Vec<Retained<NSAccessibilityCustomAction>> {
    let mut actions: Vec<(&str, Sel)> = vec![];
    if section != Section::Conflicts {
        actions.push((t("Diff zeigen"), sel!(ideGitDiff:)));
    }
    actions.extend(
        file_actions(section)
            .into_iter()
            .map(|(_, title, action)| (title, action)),
    );
    let key = RowKey::File(section, row.path().to_path_buf());
    let entries: Vec<(&str, Option<Sel>)> = actions
        .into_iter()
        .map(|(title, action)| (title, Some(action)))
        .collect();
    custom_actions(id, &key, &entries)
}

/// The menu entries of `key` as actions on the panel `id` for VoiceOver, which reaches no context menu.
pub(super) fn custom_actions(
    id: u64,
    key: &RowKey,
    entries: &[(&str, Option<Sel>)],
) -> Vec<Retained<NSAccessibilityCustomAction>> {
    entries
        .iter()
        .filter_map(|(title, action)| Some((*title, (*action)?)))
        .map(|(title, action)| {
            let key = key.clone();
            let handler = RcBlock::new(move || -> Bool {
                ide_ui_common::util::guarded((), || with_panel(id, |p| p.run_row_action(action, vec![key.clone()])));
                Bool::YES
            });
            NSAccessibilityCustomAction::initWithName_handler(
                NSAccessibilityCustomAction::alloc(),
                &ns(title),
                Some(&handler),
            )
        })
        .collect()
}

/// The symbol, title and action of each button of a file row.
fn file_actions(section: Section) -> Vec<(&'static str, &'static str, Sel)> {
    let open = ("doc.text", t("Im Editor öffnen"), sel!(ideGitOpen:));
    match section {
        Section::Conflicts => vec![open, ("checkmark", t("Als gelöst markieren"), sel!(ideGitResolve:))],
        Section::Staged => vec![open, ("minus", t("Zurücknehmen"), sel!(ideGitUnstage:))],
        _ => vec![
            ("arrow.uturn.backward", t("Verwerfen"), sel!(ideGitDiscard:)),
            open,
            ("plus", t("Vormerken"), sel!(ideGitStage:)),
        ],
    }
}

/// The file's name, folder and state in words, for VoiceOver and the tooltip.
fn describe(section: Section, row: &FileRow) -> String {
    let path = row.path().display().to_string();
    let state = match row.from() {
        Some(from) => tf("{}, von {}", &[row.mark.word(), &from.display().to_string()]),
        None => row.mark.word().to_string(),
    };
    let side = match section {
        Section::Conflicts => t("ungelöst"),
        Section::Staged => t("vorgemerkt"),
        _ => t("nicht vorgemerkt"),
    };
    tf("{}: {}, {}", &[&path, &state, side])
}

/// Colours that keep their meaning in light and dark mode and with more contrast; the letter carries it as well.
pub(super) fn mark_color(mark: Mark) -> Retained<NSColor> {
    match mark {
        Mark::Modified | Mark::TypeChanged => NSColor::systemOrangeColor(),
        Mark::Added | Mark::Untracked => NSColor::systemGreenColor(),
        Mark::Deleted => NSColor::systemRedColor(),
        Mark::Renamed | Mark::Copied => NSColor::systemBlueColor(),
        Mark::Conflict => NSColor::systemPurpleColor(),
    }
}

/// The row below a section's files that counts the ones the list leaves out.
fn rest_cell(mtm: MainThreadMarker, left_out: usize) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let rest = label(mtm, &tf("… und {} weitere Dateien", &[&left_out.to_string()]));
    rest.setTextColor(Some(&NSColor::secondaryLabelColor()));
    rest.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    cell.addSubview(&rest);
    center_y(&rest, &cell);
    activate([rest.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor())]);
    // SAFETY: The label is a subview of the cell, which keeps it.
    unsafe { cell.setTextField(Some(&rest)) };
    cell.into_super()
}

fn section_cell(mtm: MainThreadMarker, panel: &GitPanel, section: Section, count: usize) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let title = ide_ui_common::panel::heading(mtm, section.title());
    title.setContentCompressionResistancePriority_forOrientation(
        100.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    cell.addSubview(&title);
    title.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        title.leadingAnchor().constraintEqualToAnchor(&cell.leadingAnchor()),
        title.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    let number = pill(
        mtm,
        &count.to_string(),
        &NSColor::quaternaryLabelColor(),
        &NSColor::secondaryLabelColor(),
    );
    number.setHidden(section == Section::Commits);
    cell.addSubview(&number);
    number.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        number.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor()),
        number.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        title
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&number.leadingAnchor(), -scaled(30.0)),
    ]);
    let all = match section {
        Section::Staged => Some(("minus", t("Alle zurücknehmen"), sel!(ideGitUnstageAll:))),
        Section::Changes if count > 0 => Some(("plus", t("Alle vormerken"), sel!(ideGitStageAll:))),
        _ => None,
    };
    if let Some((name, description, action)) = all {
        let button = symbol_button(mtm, name, description, scaled(ACTION_POINTS), Some(panel), action);
        button.setContentTintColor(Some(&NSColor::secondaryLabelColor()));
        cell.addSubview(&button);
        button.setTranslatesAutoresizingMaskIntoConstraints(false);
        activate([
            button
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&number.leadingAnchor(), -scaled(4.0)),
            button.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        ]);
    }
    let files = match (section, count) {
        (Section::Commits, _) => tf("{}, {} Commits", &[section.title(), &count.to_string()]),
        (Section::Stashes, 1) => tf("{}, 1 Eintrag", &[section.title()]),
        (Section::Stashes, _) => tf("{}, {} Einträge", &[section.title(), &count.to_string()]),
        (_, 1) => tf("{}, 1 Datei", &[section.title()]),
        _ => tf("{}, {} Dateien", &[section.title(), &count.to_string()]),
    };
    cell.setAccessibilityLabel(Some(&ns(&files)));
    // Not the cell's text field: the source list would draw it dimmer than the panel's title.
    cell.into_super()
}

/// The menu for `keys`: file actions that fit every one of them, or a section's "all" action.
pub(crate) fn menu_entries(keys: &[RowKey], model: &super::model::Model) -> Vec<(&'static str, Option<Sel>)> {
    let files: Vec<(Section, &FileRow)> = keys
        .iter()
        .filter_map(|k| match k {
            RowKey::File(section, path) => model.file(*section, path).map(|row| (*section, row)),
            _ => None,
        })
        .collect();
    if let [RowKey::Section(section)] = keys {
        return match section {
            Section::Staged => vec![(t("Alle zurücknehmen"), Some(sel!(ideGitUnstageAll:)))],
            Section::Changes => vec![(t("Alle vormerken"), Some(sel!(ideGitStageAll:)))],
            Section::Conflicts | Section::Stashes | Section::Worktrees | Section::Commits => vec![],
        };
    }
    #[cfg(feature = "worktrees")]
    if let [RowKey::Worktree(path) | RowKey::WorktreeFile(path, _)] = keys {
        let ordered =
            matches!(keys, [RowKey::Worktree(_)]) && model.tree(path).is_some_and(|state| state.tree.order.is_some());
        return super::trees::menu(keys, ordered);
    }
    if let [RowKey::Commit(_) | RowKey::CommitFile(..)] = keys {
        return super::history::menu(keys);
    }
    if let [RowKey::Stash(_) | RowKey::StashFile(..)] = keys {
        return super::stashes::menu(keys);
    }
    if files.is_empty() {
        return vec![];
    }
    if files.iter().all(|(s, _)| *s == Section::Conflicts) {
        return vec![
            (t("Im Editor öffnen"), Some(sel!(ideGitOpen:))),
            (t("Als gelöst markieren"), Some(sel!(ideGitResolve:))),
        ];
    }
    let mut entries = vec![];
    if files.len() == 1 {
        entries.push((t("Diff zeigen"), Some(sel!(ideGitDiff:))));
    }
    entries.push((t("Im Editor öffnen"), Some(sel!(ideGitOpen:))));
    entries.push(("", None));
    if files.iter().any(|(s, _)| *s == Section::Changes) {
        entries.push((t("Vormerken"), Some(sel!(ideGitStage:))));
    }
    if files.iter().any(|(s, _)| *s == Section::Staged) {
        entries.push((t("Zurücknehmen"), Some(sel!(ideGitUnstage:))));
    }
    if files.iter().any(|(s, _)| *s == Section::Changes) {
        entries.push(("", None));
        entries.push((t("Verwerfen …"), Some(sel!(ideGitDiscard:))));
    }
    entries
}

#[cfg(test)]
mod tests;

/// A file's icon, name and folder in a row; the name is the stack's label for VoiceOver.
pub(super) fn file_text(
    mtm: MainThreadMarker,
    path: &std::path::Path,
    deleted: bool,
) -> (Retained<NSStackView>, Retained<objc2_app_kit::NSTextField>) {
    // git names an untracked folder it lists as one entry with a slash at the end, as `git status` shows it.
    let folder_row = path.as_os_str().as_encoded_bytes().ends_with(b"/");
    let icon = ide_ui_icons::image_view(mtm, path, folder_row);
    ide_ui_icons::show_scaled(&icon, path, folder_row, scaled(1.0));
    icon.widthAnchor()
        .constraintEqualToConstant(scaled(16.0))
        .setActive(true);
    let mut shown = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    if folder_row {
        shown.push('/');
    }
    let name = label(mtm, &shown);
    name.setFont(Some(&system(ide_ui_common::style::BODY)));
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    if deleted {
        name.setTextColor(Some(&NSColor::secondaryLabelColor()));
    }
    let folder = label(
        mtm,
        &path.parent().map_or_else(String::new, |p| p.display().to_string()),
    );
    folder.setFont(Some(&font_like(&ide_ui_common::style::small_system())));
    folder.setTextColor(Some(&NSColor::secondaryLabelColor()));
    folder.setLineBreakMode(NSLineBreakMode::ByTruncatingHead);
    folder.setContentCompressionResistancePriority_forOrientation(
        100.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    let text = NSStackView::new(mtm);
    text.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    text.setSpacing(scaled(ide_ui_common::style::space::SNUG));
    for view in [&*icon as &NSView, &name, &folder] {
        text.addArrangedSubview(view);
    }
    (text, name)
}

/// The mark of a file a commit or stash entry changed in `change`'s way.
pub(super) fn change_mark(change: ide_git::Change) -> Mark {
    use ide_git::Change;
    match change {
        Change::Added => Mark::Added,
        Change::Deleted => Mark::Deleted,
        Change::Renamed { .. } => Mark::Renamed,
        Change::Copied { .. } => Mark::Copied,
        Change::Unmerged => Mark::Conflict,
        Change::Modified => Mark::Modified,
    }
}

/// A file's status letter in its colour.
pub(super) fn letter_label(mtm: MainThreadMarker, mark: Mark) -> Retained<objc2_app_kit::NSTextField> {
    let letter = label(mtm, mark.letter());
    letter.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(
        scaled(ide_ui_common::style::SMALL),
        ide_ui_common::constant!(objc2_app_kit::NSFontWeightBold),
    )));
    letter.setTextColor(Some(&mark_color(mark)));
    letter.setAlignment(objc2_app_kit::NSTextAlignment::Center);
    letter
        .widthAnchor()
        .constraintEqualToConstant(scaled(12.0))
        .setActive(true);
    letter.setContentHuggingPriority_forOrientation(750.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    letter
}

/// A rounded label in `fill`, as a count or a branch beside a commit.
pub(super) fn pill(mtm: MainThreadMarker, text: &str, fill: &NSColor, color: &NSColor) -> Retained<NSView> {
    pill_with(mtm, None, text, (fill, color), TEXT_RESISTANCE)
}

/// The height of a pill with a symbol, as tall as VS Code's ref badges.
const BADGE_HEIGHT: f64 = 18.0;

/// How hard a view resists being narrower than its content unless told otherwise, as AppKit has it.
const TEXT_RESISTANCE: f32 = 750.0;

/// A pill with the symbol `symbol_name` before its text, or only the symbol when `text` is empty. Its text gives way
/// in a narrow row before that of a pill with a higher `resistance`, the symbol last.
pub(super) fn pill_with(
    mtm: MainThreadMarker,
    symbol_name: Option<&str>,
    text: &str,
    (fill, color): (&NSColor, &NSColor),
    resistance: f32,
) -> Retained<NSView> {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    let with_symbol = symbol_name.is_some();
    row.setSpacing(scaled(ide_ui_common::style::space::XXS));
    let vertical = scaled(if with_symbol { 0.0 } else { 1.0 });
    row.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: vertical,
        left: scaled(if with_symbol { 5.0 } else { 6.0 }),
        bottom: vertical,
        right: scaled(6.0),
    });
    if let Some(image) = symbol_name.and_then(|name| ide_ui_common::util::symbol(name, "")) {
        let icon = objc2_app_kit::NSImageView::imageViewWithImage(&image, mtm);
        icon.setSymbolConfiguration(Some(
            &objc2_app_kit::NSImageSymbolConfiguration::configurationWithPointSize_weight(
                scaled(10.0),
                ide_ui_common::constant!(objc2_app_kit::NSFontWeightRegular),
            ),
        ));
        icon.setContentTintColor(Some(color));
        icon.setContentCompressionResistancePriority_forOrientation(
            TEXT_RESISTANCE + 10.0,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        ide_ui_common::util::hide_from_voiceover(&icon);
        row.addArrangedSubview(&icon);
    }
    if !text.is_empty() {
        let words = label(mtm, text);
        let font = if with_symbol {
            NSFont::systemFontOfSize(scaled(NSFont::systemFontSize() - 1.0))
        } else {
            NSFont::monospacedDigitSystemFontOfSize_weight(
                scaled(NSFont::smallSystemFontSize()),
                ide_ui_common::constant!(objc2_app_kit::NSFontWeightMedium),
            )
        };
        words.setFont(Some(&font));
        words.setTextColor(Some(color));
        words.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        words.setContentCompressionResistancePriority_forOrientation(
            resistance,
            objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
        );
        row.addArrangedSubview(&words);
    }
    let pill = objc2_app_kit::NSBox::new(mtm);
    pill.setBoxType(objc2_app_kit::NSBoxType::Custom);
    pill.setTitlePosition(objc2_app_kit::NSTitlePosition::NoTitle);
    pill.setBorderWidth(0.0);
    pill.setCornerRadius(scaled(if with_symbol { BADGE_HEIGHT / 2.0 } else { 7.0 }));
    pill.setFillColor(fill);
    pill.setContentViewMargins(NSSize::new(0.0, 0.0));
    if let Some(content) = pill.contentView() {
        content.addSubview(&row);
        ide_ui_common::util::pin_edges(&row, &content);
    }
    if with_symbol {
        // The stack's insets across do not make the box taller, so it gets its height here.
        pill.heightAnchor()
            .constraintEqualToConstant(scaled(BADGE_HEIGHT))
            .setActive(true);
    }
    pill.setContentHuggingPriority_forOrientation(750.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    pill.setContentCompressionResistancePriority_forOrientation(
        740.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    pill.into_super()
}
