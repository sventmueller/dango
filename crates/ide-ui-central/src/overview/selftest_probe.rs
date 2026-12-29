//! What the self-test reads from and does with the overview, kept out of its production code.

use super::*;

impl OverviewView {
    /// What the list says row by row, a heading marked with "#"; the title of what stands in its place without one.
    pub(crate) fn texts(&self) -> Vec<String> {
        let rows = self.ivars().rows.borrow();
        if rows.is_empty() {
            let away = self.ivars().away.borrow();
            let title = self
                .words(&self.ivars().page.borrow(), None, away.as_ref())
                .map(|state| state.title.to_owned());
            return title.into_iter().collect();
        }
        (rows.iter())
            .map(|row| match row {
                Row::Heading(title) => format!("#{title}"),
                Row::Entry(entry) => entry.spoken(),
            })
            .collect()
    }

    fn row_with(&self, title: &str) -> Option<usize> {
        let rows = self.ivars().rows.borrow();
        rows.iter()
            .position(|row| row.entry().is_some_and(|entry| entry.line.title == title))
    }

    /// Selects the entry titled `title`; whether there is one.
    pub(crate) fn pick(&self, title: &str) -> bool {
        let id = self
            .row_with(title)
            .and_then(|row| self.entry(row, |entry| entry.line.id.clone()));
        self.select(id.as_deref());
        id.is_some()
    }

    pub(crate) fn picked(&self) -> Option<String> {
        let row = usize::try_from(self.ivars().ui.get()?.table.selectedRow()).ok()?;
        self.entry(row, |entry| entry.line.title.clone())
    }

    /// Presses Return on the selected entry.
    pub(crate) fn press_return(&self) -> bool {
        self.ivars().ui.get().is_some_and(|ui| ui.table.open_selected())
    }

    /// Whether every text of the entry titled `title` fits its cell.
    pub(crate) fn shows_whole(&self, title: &str) -> bool {
        let Some(ui) = self.ivars().ui.get() else { return false };
        self.row_with(title).is_some_and(|row| {
            let height = ui.table.rectOfRow(row.cast_signed()).size.height;
            height + 0.5 >= self.height(row)
        })
    }

    /// Where the first row stands in its window.
    pub(crate) fn first_row(&self) -> Option<objc2_foundation::NSRect> {
        self.layoutSubtreeIfNeeded();
        let table = &self.ivars().ui.get()?.table;
        (table.numberOfRows() > 0).then(|| table.convertRect_toView(table.rectOfRow(0), None))
    }

    /// Puts the keyboard's focus into the list.
    pub(crate) fn focus(&self) {
        if let (Some(ui), Some(window)) = (self.ivars().ui.get(), self.window()) {
            window.makeFirstResponder(Some(&ui.table));
        }
    }
}
