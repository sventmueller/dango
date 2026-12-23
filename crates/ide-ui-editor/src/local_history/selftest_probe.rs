//! The self-test's hooks of `local_history.rs`.

use super::*;

/// What the local history sheet of an editor shows, for the self-test.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistorySeen {
    /// The titles of the versions, newest first.
    pub titles: Vec<String>,
    /// Whether each version was kept before a change from outside rather than at a save, newest first.
    pub replaced: Vec<bool>,
    /// The version whose differences show, by its place in the list.
    pub shown: Option<usize>,
    /// The differences to the editor's text, as the sheet writes them.
    pub differences: String,
    /// Whether "Wiederherstellen" can be pressed.
    pub restorable: bool,
}

fn sheet(view: &EditorTextView) -> Option<Retained<HistorySheet>> {
    view.ivars().around.history.borrow().clone()?.downcast().ok()
}

/// The local history sheet of `view` while it shows, for the self-test.
pub fn history_sheet(view: &EditorTextView) -> Option<HistorySeen> {
    let sheet = sheet(view)?;
    let ivars = sheet.ivars();
    let differences = ivars
        .diff
        .get()
        .map(|diff| diff.string().to_string())
        .unwrap_or_default();
    Some(HistorySeen {
        titles: ivars
            .popup
            .get()
            .map(|popup| popup.itemTitles().iter().map(|title| title.to_string()).collect())
            .unwrap_or_default(),
        replaced: ivars
            .entries
            .iter()
            .map(|entry| entry.reason == Reason::Replaced)
            .collect(),
        shown: ivars.shown.borrow().as_ref().map(|(index, _)| *index),
        differences,
        restorable: ivars.restore.get().is_some_and(|restore| restore.isEnabled()),
    })
}

/// Chooses the version at `index` in the sheet of `view` as its list does, for the self-test.
pub fn pick_history_version(view: &EditorTextView, index: usize) {
    let Some(sheet) = sheet(view) else { return };
    if let (Some(popup), Ok(index)) = (sheet.ivars().popup.get(), isize::try_from(index)) {
        popup.selectItemAtIndex(index);
    }
    pick(&sheet);
}

/// Presses "Wiederherstellen" in the sheet of `view`, for the self-test.
pub fn restore_history_version(view: &EditorTextView) {
    if let Some(restore) = sheet(view).and_then(|sheet| sheet.ivars().restore.get().cloned()) {
        // SAFETY: A click on the sheet's own button with no sender, as the mouse makes it.
        unsafe { restore.performClick(None) };
    }
}

/// How many versions the local history keeps of the file of `view`, read from the disk on the main thread, for the
/// self-test, which waits for the history's writes this way.
pub fn history_versions(view: &EditorTextView) -> usize {
    let path = view.document().path().map(PathBuf::from);
    match (path, crate::host::local_history()) {
        (Some(path), Some(history)) => history.versions(&path).map_or(0, |entries| entries.len()),
        _ => 0,
    }
}
