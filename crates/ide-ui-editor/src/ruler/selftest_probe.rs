//! The self-test's hooks of `ruler.rs`.

use super::*;

impl LineNumbers {
    /// Whether the margin before the numbers holds a test's symbol whole, for the self-test.
    pub(crate) fn holds_test_symbol(&self) -> bool {
        self.ivars().margin.get() >= TEST_MARGIN
    }

    /// Whether the mouse is over the column, for the self-test.
    pub(crate) fn hovered(&self) -> bool {
        self.ivars().hovered.get()
    }

    /// How far above the first line on screen in `editor` the column shows that line's number, in points on screen,
    /// for the self-test.
    pub(crate) fn offset_from(&self, editor: &EditorTextView) -> Option<f64> {
        let row = rows(editor).into_iter().next()?;
        let top = NSPoint::new(0.0, row.y);
        Some(self.convertPoint_toView(top, None).y - editor.convertPoint_toView(top, None).y)
    }
}

impl LineNumbers {
    /// The tooltips the column offers for what it drew last, each with the top of its place in the column, for the
    /// self-test.
    pub(crate) fn offered_tips(&self) -> Vec<(f64, String)> {
        self.ivars()
            .offered
            .borrow()
            .iter()
            .map(|(area, text)| (area.origin.y, text.clone()))
            .collect()
    }
}
