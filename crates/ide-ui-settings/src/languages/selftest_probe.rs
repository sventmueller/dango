//! The self-test's hooks of `languages.rs`, kept out of its production code; callers name them `selftest`.

/// What the self-test reads from and does with the languages, through the code their controls run.
pub(crate) mod selftest {
    use objc2::DefinedClass;
    use objc2_foundation::NSIndexSet;

    use crate::languages::Languages;
    use crate::model::languages::{Act, ToolLine};

    /// The languages with how each stands, and how many rows their list counts.
    pub(crate) fn rows(owner: &Languages) -> (Vec<Vec<String>>, isize) {
        let shown = owner.ivars().views.get().map_or(0, |views| views.table.numberOfRows());
        let rows = (0..owner.ivars().rows.borrow().len())
            .map(|row| (0..2).filter_map(|column| owner.cell(row, column)).collect())
            .collect();
        (rows, shown)
    }

    /// Chooses the language in `row` and gives its tools as they show.
    pub(crate) fn choose(owner: &Languages, row: usize) -> Vec<ToolLine> {
        if let Some(views) = owner.ivars().views.get() {
            views
                .table
                .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
        }
        owner.ivars().lines.borrow().clone()
    }

    /// Picks the last item of the menu of who checks the chosen language, as a click does, and gives its words; or
    /// goes back to the first, "automatic".
    pub(crate) fn choose_checker(owner: &Languages, last: bool) -> Option<String> {
        owner.ivars().choosing.pick_checker(last)
    }

    /// Presses the button of the first shown tool that copies a command.
    pub(crate) fn copy_command(owner: &Languages) -> Option<&'static str> {
        let line = owner
            .ivars()
            .lines
            .borrow()
            .iter()
            .find(|line| matches!(line.act(), Act::Copy(_)))
            .cloned()?;
        owner.act(&line);
        match *line.act() {
            Act::Copy(command) => Some(command),
            _ => None,
        }
    }
}
