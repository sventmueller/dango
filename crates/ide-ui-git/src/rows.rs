//! The rows of the Git list: section headers with their "all" buttons, files with status letters and buttons that show
//! on hover; and the list itself, which lines its rows up as VS Code does and takes keyboard commands. The graph's
//! rows are in `history`.

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSAccessibilityCustomAction, NSButton, NSEvent, NSEventModifierFlags, NSOutlineView, NSStackView,
    NSTableCellView, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::cells::{file_text, letter_label, pill};
use super::hover::HoverCell;
use super::model::{FileRow, Mark, RowKey, Section};
use super::panel::GitPanel;
use super::row_actions::{custom_actions, has_history, history_entry};
use ide_ui_common::paint;
use ide_ui_common::panel::KeyedTree;
use ide_ui_common::ui_size::{font_like, scaled};
use ide_ui_common::util::{activate, center_y, label, ns, symbol_button};

const ACTION_POINTS: f64 = 12.0;

/// Return and the Return of the number block.
const RETURN_KEYS: [u16; 2] = [36, 76];
const SPACE_KEY: u16 = 49;
const DELETE_KEY: u16 = 51;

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
            super::staging::toggle(&panel, panel.selected_keys());
        } else if code == DELETE_KEY && command {
            panel.discard(&panel.selected_keys());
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
        KeyedTree::key_at(self, row)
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
}

/// The row `row` of `outline`, or the selection when `row` is part of it or none.
pub(crate) fn keys_around(outline: &NSOutlineView, row: isize) -> Vec<RowKey> {
    if row >= 0 && !outline.isRowSelected(row) {
        return KeyedTree::key_at(outline, row).into_iter().collect();
    }
    KeyedTree::selected(outline)
}

/// The cell of the row of `key`, built anew.
pub(crate) fn cell(panel: &GitPanel, key: &RowKey) -> Option<Retained<NSView>> {
    let state = panel.read();
    let mtm = panel.mtm();
    match key {
        RowKey::Section(section) => {
            let (count, scope) = (state.model.len(*section), state.scope);
            drop(state);
            let cell = section_cell(mtm, panel, *section, count);
            if *section == Section::Commits {
                add_scope(&cell, &super::graph_scope::popup(panel, mtm, scope));
            }
            Some(cell)
        }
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
            Some(super::trees::cell(panel, mtm, &tree))
        }
        #[cfg(feature = "worktrees")]
        RowKey::WorktreeFile(tree, file) => {
            let change = state.model.tree(tree)?.changed.iter().find(|f| f.path == *file)?.change;
            drop(state);
            Some(super::trees::file_cell(panel, mtm, tree, file, change))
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
        button.setContentTintColor(Some(&paint::text_muted()));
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
    let mut entries: Vec<(&str, Option<Sel>)> = actions
        .into_iter()
        .map(|(title, action)| (title, Some(action)))
        .collect();
    if row.mark != Mark::Untracked && !row.is_folder() {
        entries.push(history_entry());
    }
    custom_actions(id, &key, &entries)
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

/// The row below a section's files that counts the ones the list leaves out.
fn rest_cell(mtm: MainThreadMarker, left_out: usize) -> Retained<NSView> {
    let cell = NSTableCellView::new(mtm);
    let rest = label(mtm, &tf("… und {} weitere Dateien", &[&left_out.to_string()]));
    rest.setTextColor(Some(&paint::text_muted()));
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
    let number = pill(mtm, &count.to_string(), &paint::faint_ground(), &paint::text_muted());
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
        button.setContentTintColor(Some(&paint::text_muted()));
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

/// Puts `popup`, which chooses the branches of the graph, at the end of its section's header row `cell`.
fn add_scope(cell: &NSView, popup: &NSView) {
    cell.addSubview(popup);
    center_y(popup, cell);
    let mut constraints = vec![popup.trailingAnchor().constraintEqualToAnchor(&cell.trailingAnchor())];
    if let Some(title) = cell.subviews().firstObject() {
        let gap = scaled(ide_ui_common::style::space::M);
        constraints.push(
            title
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor_constant(&popup.leadingAnchor(), -gap),
        );
    }
    activate(constraints);
}

/// The menu for `keys`: file actions that fit every one of them, or a section's "all" action; for a single file its
/// history follows the entries that show it.
pub(crate) fn menu_entries(keys: &[RowKey], model: &super::model::Model) -> Vec<(&'static str, Option<Sel>)> {
    let mut entries = own_entries(keys, model);
    if let [key] = keys
        && has_history(model, key)
    {
        let shows = [sel!(ideGitDiff:), sel!(ideGitOpen:)];
        let after = entries
            .iter()
            .rposition(|(_, action)| action.is_some_and(|action| shows.contains(&action)));
        entries.insert(after.map_or(0, |at| at + 1), history_entry());
    }
    entries
}

fn own_entries(keys: &[RowKey], model: &super::model::Model) -> Vec<(&'static str, Option<Sel>)> {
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
            Section::Commits => super::graph_scope::entries()
                .map(|(title, action, _)| (title, Some(action)))
                .to_vec(),
            Section::Conflicts | Section::Stashes | Section::Worktrees => vec![],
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
