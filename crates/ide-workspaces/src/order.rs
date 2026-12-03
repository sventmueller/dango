//! The order and choice of a window's workspaces: a pinned one, such as a terminal of the window's own, stays first and
//! is never the workspace a folder opens in, a dragged row lands behind it, and a workspace comes forward with its
//! selected tab, else its first.

use std::rc::Rc;

use crate::ordered::{Keyed, Ordered};

/// An item of an ordered list that may be pinned to its start, as a window's own terminal workspace is.
pub trait Pinned: Keyed {
    /// Whether it stays at the start.
    fn pinned(&self) -> bool;
}

/// Moves item `id` to `index`, as the user dragged its row, never above the pinned items nor a pinned one itself;
/// whether it was moved.
pub fn move_row<T: Pinned>(items: &mut Ordered<T>, id: T::Id, index: usize) -> bool {
    let fixed = items.items().iter().take_while(|item| item.pinned()).count();
    if items.get(id).is_none_or(|item| item.pinned()) {
        return false;
    }
    items.move_to(id, index.max(fixed));
    true
}

/// The first item not pinned that `matches`, as a folder or machine opens in its workspace and never in a pinned one.
pub fn known<T: Pinned>(items: &Ordered<T>, matches: impl Fn(&T) -> bool) -> Option<Rc<T>> {
    items
        .items()
        .iter()
        .find(|item| !item.pinned() && matches(item))
        .cloned()
}

/// The item that comes forward with a list: its selected one, else its first.
pub fn front<T: Keyed>(items: &Ordered<T>) -> Option<Rc<T>> {
    items.selected().or_else(|| items.items().first().cloned())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Row {
        id: u64,
        pinned: bool,
        folder: &'static str,
    }

    impl Keyed for Row {
        type Id = u64;

        fn key(&self) -> u64 {
            self.id
        }
    }

    impl Pinned for Row {
        fn pinned(&self) -> bool {
            self.pinned
        }
    }

    fn rows() -> Ordered<Row> {
        let mut rows = Ordered::new();
        for (id, folder) in [(1, "~"), (2, "~/a"), (3, "~"), (4, "~/b")] {
            rows.push(Rc::new(Row {
                id,
                pinned: id == 1,
                folder,
            }));
        }
        rows
    }

    fn ids(rows: &Ordered<Row>) -> Vec<u64> {
        rows.items().iter().map(|row| row.id).collect()
    }

    #[test]
    fn a_dragged_row_lands_behind_the_terminal_which_stays() {
        let mut rows = rows();
        assert!(move_row(&mut rows, 4, 0));
        assert_eq!(ids(&rows), [1, 4, 2, 3], "never above the Terminal");
        assert!(move_row(&mut rows, 2, 3));
        assert_eq!(ids(&rows), [1, 4, 3, 2]);
        assert!(!move_row(&mut rows, 1, 2), "the Terminal itself stays");
        assert!(!move_row(&mut rows, 9, 1));
        assert_eq!(ids(&rows), [1, 4, 3, 2]);
    }

    #[test]
    fn a_folder_opens_in_its_workspace_and_never_in_the_terminal() {
        let rows = rows();
        assert_eq!(known(&rows, |row| row.folder == "~").map(|row| row.id), Some(3));
        assert_eq!(known(&rows, |row| row.folder == "~/c").map(|row| row.id), None);
    }

    #[test]
    fn a_list_comes_forward_with_its_selected_item_else_its_first() {
        let mut rows = rows();
        assert_eq!(front(&rows).map(|row| row.id), Some(1));
        rows.select(3);
        assert_eq!(front(&rows).map(|row| row.id), Some(3));
        assert!(front(&Ordered::<Row>::new()).is_none());
    }
}
