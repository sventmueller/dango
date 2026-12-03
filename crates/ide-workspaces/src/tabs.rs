//! Which tab comes forward: whether choosing a tab brings its window to the front or swaps the tab group on
//! screen for its workspace's, whether a tab that took the keyboard still needs taking up, the place ⌘1 to ⌘9 pick in
//! a tab bar and where a dragged tab lands.

/// How choosing a tab brings it forward.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bring {
    /// Its window is on screen and comes to the front.
    Front,
    /// Its workspace's group comes back in place of the group of tab `replacing`'s window.
    Swap {
        /// The tab whose window's group leaves the screen.
        replacing: u64,
    },
}

/// How choosing tab `tab`, whose window is `shown` on screen or not, brings it forward: off screen in place of the
/// group of `last_key`, the tab that had the keyboard last, else of its own.
pub fn bring(tab: u64, shown: bool, last_key: Option<u64>) -> Bring {
    if shown {
        Bring::Front
    } else {
        Bring::Swap {
            replacing: last_key.unwrap_or(tab),
        }
    }
}

/// Whether tab `tab` taking the keyboard is still to be taken up, unless AppKit told of it already while bringing its
/// window forward: then it had the keyboard last and is selected.
pub fn needs_key(tab: u64, last_key: Option<u64>, selected: Option<u64>) -> bool {
    last_key != Some(tab) || selected != Some(tab)
}

/// The place in a tab bar of `count` tabs that ⌘1 to ⌘8 pick, `index`, or ⌘9, the last; none past the end.
pub fn pick(count: usize, index: Option<usize>) -> Option<usize> {
    match index {
        Some(index) => (index < count).then_some(index),
        None => count.checked_sub(1),
    }
}

/// Where a tab dragged to `index` lands in a tab bar of `count` tabs: no further than the end, and nowhere without
/// another tab to pass.
pub fn drop_place(count: usize, index: usize) -> Option<usize> {
    (count >= 2).then(|| index.min(count - 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tab_off_screen_swaps_its_group_in_place_of_the_one_with_the_keyboard() {
        assert_eq!(bring(4, true, Some(2)), Bring::Front);
        assert_eq!(bring(4, false, Some(2)), Bring::Swap { replacing: 2 });
        assert_eq!(bring(4, false, None), Bring::Swap { replacing: 4 });
    }

    #[test]
    fn a_key_tab_is_taken_up_once() {
        assert!(!needs_key(3, Some(3), Some(3)), "AppKit told of it already");
        assert!(needs_key(3, Some(2), Some(3)));
        assert!(needs_key(3, Some(3), Some(2)), "another tab is selected meanwhile");
        assert!(needs_key(3, None, None));
    }

    #[test]
    fn numbers_pick_a_place_and_nine_the_last() {
        assert_eq!(pick(3, Some(0)), Some(0));
        assert_eq!(pick(3, Some(2)), Some(2));
        assert_eq!(pick(3, Some(5)), None);
        assert_eq!(pick(3, None), Some(2));
        assert_eq!(pick(0, None), None);
    }

    #[test]
    fn a_dragged_tab_lands_within_the_bar() {
        assert_eq!(drop_place(4, 1), Some(1));
        assert_eq!(drop_place(4, 9), Some(3));
        assert_eq!(drop_place(1, 0), None);
    }
}
