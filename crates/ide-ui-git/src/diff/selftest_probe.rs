//! The self-test's hooks of `diff.rs`.

use super::*;

pub(crate) fn find(controller: &(impl AsWorkspace + ?Sized), key: &str) -> Option<Retained<DiffTab>> {
    let controller = &controller.as_workspace();
    crate::host::host()
        .state()
        .shared
        .diff_tabs
        .live()
        .into_iter()
        .find(|tab| {
            let ivars = tab.ivars();
            let own = match &ivars.commit {
                Some(Fixed::Commit(hash)) => commit_key(hash, &ivars.path),
                Some(Fixed::Stash(hash, _)) => stash_key(hash, &ivars.path),
                #[cfg(feature = "worktrees")]
                Some(Fixed::Since(..)) => since_key(&ivars.repo_root, &ivars.path),
                Some(Fixed::Version(_)) => return false,
                None => self::key(&ivars.path, ivars.staged),
            };
            own == key && ivars.controller == *controller
        })
}

impl DiffTab {
    /// The lines on view in the unified layout as their cells show them, for the self-test.
    pub(crate) fn shown_lines(&self) -> Vec<crate::probe::DiffLine> {
        (0..self.ui().lines.table.numberOfRows())
            .filter(|row| matches!(self.row(*row), Some(diff_view::Row::Line(..))))
            .filter_map(|row| self.line_at(row, "mark", "text"))
            .collect()
    }

    /// The rows on view in two columns as their cells show them, the old side first, for the self-test.
    pub(crate) fn shown_sides(&self) -> Vec<[Option<crate::probe::DiffLine>; 2]> {
        (0..self.ui().lines.table.numberOfRows())
            .filter(|row| matches!(self.row(*row), Some(diff_view::Row::Pair(..))))
            .map(|row| {
                [
                    self.line_at(row, "old.mark", "old.text"),
                    self.line_at(row, "new.mark", "new.text"),
                ]
            })
            .collect()
    }

    /// The line of `row` in the columns `mark` and `text`, if it has one there.
    fn line_at(&self, row: isize, mark: &str, text: &str) -> Option<crate::probe::DiffLine> {
        let table = &self.ui().lines.table;
        let field = |id: &str| {
            let column = table.columnWithIdentifier(&ide_ui_common::util::ns(id));
            (column >= 0)
                .then(|| table.viewAtColumn_row_makeIfNecessary(column, row, true))
                .flatten()
                .and_then(|view| view.downcast::<objc2_app_kit::NSTextField>().ok())
        };
        let (marker, shown) = (field(mark)?, field(text)?);
        Some(crate::probe::DiffLine {
            marker: marker.stringValue().to_string(),
            text: shown.stringValue().to_string(),
            marked: marked_words(&shown.attributedStringValue()),
            tooltip: marker.toolTip().map(|tip| tip.to_string()),
        })
    }

    /// Whether each row is as tall as the text of either side needs, so nothing is cut off.
    pub(crate) fn sides_fit(&self) -> bool {
        let table = &self.ui().lines.table;
        (0..table.numberOfRows()).all(|row| {
            ["old.text", "new.text"].iter().all(|id| {
                let column = table.columnWithIdentifier(&ide_ui_common::util::ns(id));
                let field = (column >= 0)
                    .then(|| table.viewAtColumn_row_makeIfNecessary(column, row, true))
                    .flatten()
                    .and_then(|view| view.downcast::<objc2_app_kit::NSTextField>().ok());
                field.is_none_or(|field| {
                    let mut room = field.bounds();
                    let height = room.size.height;
                    room.size.height = 100_000.0;
                    field
                        .cell()
                        .is_none_or(|cell| cell.cellSizeForBounds(room).height <= height + 0.5)
                })
            })
        })
    }

    /// Clicks the switch between the layouts, on the one with two columns or not.
    pub(crate) fn click_columns(&self, two: bool) {
        let switch = &self.ui().lines.switch;
        switch.setSelectedSegment(isize::from(two));
        // SAFETY: The control sends its own action to its own target, as a click does.
        unsafe { switch.sendAction_to(switch.action(), switch.target().as_deref()) };
    }

    /// Whether the tab offers "Konflikte lösen".
    pub(crate) fn offers_resolve(&self) -> bool {
        !self.ui().resolve.isHidden()
    }
}

/// The parts of `text` drawn on a ground of their own.
fn marked_words(text: &objc2_foundation::NSAttributedString) -> Vec<String> {
    let whole = text.string().to_string();
    let units: Vec<u16> = whole.encode_utf16().collect();
    let key = ide_ui_common::constant!(objc2_app_kit::NSBackgroundColorAttributeName);
    let mut words = Vec::new();
    let mut at = 0;
    while at < units.len() {
        let mut range = objc2_foundation::NSRange::new(0, 0);
        // SAFETY: `at` lies inside the string and `range` is a valid place for the effective range.
        let ground = unsafe { text.attribute_atIndex_effectiveRange(key, at, &mut range) };
        let end = (range.location + range.length).max(at + 1).min(units.len());
        if ground.is_some() {
            words.push(String::from_utf16_lossy(&units[at..end]));
        }
        at = end;
    }
    words
}
