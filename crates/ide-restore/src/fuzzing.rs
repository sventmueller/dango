//! Entry points for the fuzz targets in `fuzz/`.

use ide_layout::panes::layout::Node;
use ide_layout::panes::{PaneTree, Place};

use crate::SavedSession;

/// Reads `bytes` as the unsealed state, as the start reads it, and divides each stored tab into its panes as
/// `Panes::from_layout` does, a number standing for each session's view. A state read must read back the same once
/// stored again, and each tab's panes must hold every session of its layout, with shares that add up to one.
pub fn restore(bytes: &[u8]) {
    let Ok(saved) = crate::read(bytes) else {
        return;
    };
    let stored = serde_json::to_vec(&saved).unwrap_or_default();
    assert_eq!(crate::read(&stored).as_ref(), Ok(&saved), "the state read back");
    let mut views = 0;
    for workspace in saved.windows.iter().flat_map(|window| &window.workspaces) {
        for tab in &workspace.layout.tabs {
            panes(&tab.root, &mut views);
        }
    }
}

fn panes(root: &Node<SavedSession>, views: &mut u64) {
    let mut tree: PaneTree<u64> = PaneTree::new();
    let built = tree.build(root);
    let mut opened = Vec::new();
    for (pane, saved) in &built {
        for index in 0..saved.documents.len() {
            *views += 1;
            tree.insert(*views, Place::Into(*pane, None));
            if index == saved.selected {
                tree.select(*views);
            }
            opened.push(*views);
        }
    }
    tree.prune();
    if let Some((first, _)) = built.first() {
        tree.set_active(*first);
    }
    let mut held = tree.documents();
    held.sort_unstable();
    assert_eq!(held, opened, "the sessions of the stored tab");
    for split in tree.root().splits() {
        let shares = split.shares();
        assert_eq!(shares.len(), split.children().len(), "a share for each part");
        assert!(
            shares.iter().all(|share| share.is_finite() && *share >= 0.0),
            "{shares:?}"
        );
        let total: f64 = shares.iter().sum();
        assert!(
            shares.is_empty() || (total - 1.0).abs() < 1e-6,
            "shares adding up to {total}"
        );
    }
}
