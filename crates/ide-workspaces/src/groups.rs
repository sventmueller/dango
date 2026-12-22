//! How the windows of a workspace come together as a native tab group: the order in which windows off screen
//! join the one that comes forward, how Merge All Windows gathers them around the group in front, and whose tab bar
//! order the workspaces take over.

/// Splits `hidden`, windows in their workspace's order, around the one that comes forward, the first `front` picks or
/// else the first: that window, those before it and those after it, so that the group keeps the workspace's order.
pub fn around<T>(hidden: &[T], front: impl Fn(&T) -> bool) -> Option<(&T, &[T], &[T])> {
    let at = hidden.iter().position(front).unwrap_or_default();
    let shown = hidden.get(at)?;
    Some((shown, &hidden[..at], &hidden[at + 1..]))
}

/// How a window joins a tab group as Merge All Windows gathers its workspace, by places in the workspace's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Join {
    /// The window at `window` goes right before the group's window at `member`.
    Before {
        /// The window that joins.
        window: usize,
        /// The group's window it goes before.
        member: usize,
    },
    /// The window at `window` goes right after the one at `previous`.
    After {
        /// The window that joins.
        window: usize,
        /// The window it goes after.
        previous: usize,
    },
}

/// How the windows of a workspace, in its order and each `in_group` or not, join the group: those before its first
/// window go right before that one, each other one right after the window before it.
pub fn merge(in_group: &[bool]) -> Vec<Join> {
    let mut joins = Vec::new();
    let mut waiting = Vec::new();
    let mut last = None;
    for (window, &member) in in_group.iter().enumerate() {
        if member {
            joins.extend(waiting.drain(..).map(|early| Join::Before {
                window: early,
                member: window,
            }));
        } else if let Some(previous) = last {
            joins.push(Join::After { window, previous });
        } else {
            waiting.push(window);
            continue;
        }
        last = Some(window);
    }
    joins
}

/// The tab groups of the windows of `tabs`, each once with the first of `tabs` in it, as `group` gives the tabs of a
/// tab's group in the order of its tab bar; only those of more than one tab, as a single tab has no order to take over.
pub fn orders(tabs: &[u64], group: impl Fn(u64) -> Vec<u64>) -> Vec<(u64, Vec<u64>)> {
    let mut seen: Vec<u64> = Vec::new();
    let mut orders = Vec::new();
    for tab in tabs {
        if seen.contains(tab) {
            continue;
        }
        let ids = group(*tab);
        seen.extend(&ids);
        if ids.len() > 1 {
            orders.push((*tab, ids));
        }
    }
    orders
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_group_comes_back_in_order_around_its_tab_in_front() {
        let hidden = [1, 2, 3, 4];
        let (shown, before, after) = around(&hidden, |tab| *tab == 3).unwrap();
        assert_eq!((*shown, before, after), (3, &[1, 2][..], &[4][..]));
        let (shown, before, after) = around(&hidden, |_| false).unwrap();
        assert_eq!(
            (*shown, before, after),
            (1, &[][..], &[2, 3, 4][..]),
            "without its tab among them the first shows"
        );
        assert!(around::<u64>(&[], |_| true).is_none());
    }

    #[test]
    fn merging_gathers_the_windows_around_the_group_in_the_workspaces_order() {
        let joins = merge(&[false, true, false, false, true, false]);
        assert_eq!(
            joins,
            [
                Join::Before { window: 0, member: 1 },
                Join::After { window: 2, previous: 1 },
                Join::After { window: 3, previous: 2 },
                Join::After { window: 5, previous: 4 },
            ]
        );
        assert!(merge(&[true, true]).is_empty(), "a group with every window stays");
        assert_eq!(
            merge(&[false, false, true]),
            [
                Join::Before { window: 0, member: 2 },
                Join::Before { window: 1, member: 2 }
            ],
            "windows before the group keep their order"
        );
    }

    #[test]
    fn each_group_gives_its_order_once() {
        let groups = |tab: u64| match tab {
            1 | 3 => vec![3, 1],
            2 => vec![2],
            _ => vec![4, 5],
        };
        assert_eq!(orders(&[1, 2, 3, 4, 5], groups), [(1, vec![3, 1]), (4, vec![4, 5])]);
    }
}
