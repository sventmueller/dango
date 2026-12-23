//! The self-test's hooks of `diff.rs`.

use super::*;

/// The diff tab showing `key` in `controller`'s workspace.
pub(crate) fn find(controller: &(impl AsWorkspace + ?Sized), key: &str) -> Option<Retained<DiffTab>> {
    let controller = &controller.as_workspace();
    crate::host::state().shared.diff_tabs.live().into_iter().find(|tab| {
        let ivars = tab.ivars();
        let own = match &ivars.commit {
            Some(Fixed::Commit(hash)) => commit_key(hash, &ivars.path),
            Some(Fixed::Stash(hash, _)) => stash_key(hash, &ivars.path),
            #[cfg(feature = "worktrees")]
            Some(Fixed::Since(..)) => since_key(&ivars.repo_root, &ivars.path),
            None => self::key(&ivars.path, ivars.staged),
        };
        own == key && ivars.controller == *controller
    })
}

impl DiffTab {
    /// The lines on view as their cells show them, for the self-test.
    pub(crate) fn shown_lines(&self) -> Vec<crate::probe::DiffLine> {
        let table = &self.ui().table;
        let column = |id: &str| {
            let index = table.columnWithIdentifier(&ide_ui_common::util::ns(id));
            (index >= 0).then_some(index)
        };
        let (Some(mark), Some(text)) = (column("mark"), column("text")) else {
            return Vec::new();
        };
        let field = |column: isize, row: isize| {
            table
                .viewAtColumn_row_makeIfNecessary(column, row, true)
                .and_then(|view| view.downcast::<objc2_app_kit::NSTextField>().ok())
        };
        (0..table.numberOfRows())
            .filter(|row| matches!(self.row(*row), Some(crate::diff_view::Row::Line(..))))
            .filter_map(|row| {
                let (marker, shown) = (field(mark, row)?, field(text, row)?);
                Some(crate::probe::DiffLine {
                    marker: marker.stringValue().to_string(),
                    text: shown.stringValue().to_string(),
                    marked: marked_words(&shown.attributedStringValue()),
                    tooltip: marker.toolTip().map(|tip| tip.to_string()),
                })
            })
            .collect()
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
