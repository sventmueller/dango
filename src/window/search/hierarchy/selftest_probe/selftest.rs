use objc2::DefinedClass;

use crate::window::search::hierarchy::{HierarchyPanel, index_of};

/// The rows on show, each with its level and name.
pub(crate) fn rows(panel: &HierarchyPanel) -> Vec<(isize, String)> {
    let Some(views) = panel.ivars().views.get() else {
        return vec![];
    };
    (0..views.outline.numberOfRows())
        .filter_map(|row| {
            let item = views.outline.itemAtRow(row)?;
            let index = index_of(&item)?;
            let name = panel
                .with_entry(|e| e.nodes.get(index).map(|n| n.item.name.clone()))
                .flatten()?;
            Some((views.outline.levelForRow(row), name))
        })
        .collect()
}

/// Opens row `row` as its disclosure triangle does.
pub(crate) fn expand(panel: &HierarchyPanel, row: isize) {
    if let Some(views) = panel.ivars().views.get()
        && let Some(item) = views.outline.itemAtRow(row)
    {
        // SAFETY: The item is one the data source handed out, kept alive by its node.
        unsafe { views.outline.expandItem(Some(&item)) };
    }
}

/// Clicks segment `segment` of the direction switch.
pub(crate) fn choose_direction(panel: &HierarchyPanel, segment: isize) {
    if let Some(views) = panel.ivars().views.get() {
        views.direction.setSelectedSegment(segment);
    }
    panel.switch_direction();
}

/// The titles of the menu of earlier searches.
pub(crate) fn history(panel: &HierarchyPanel) -> Vec<String> {
    panel.ivars().views.get().map_or_else(Vec::new, |views| {
        views.history.itemTitles().iter().map(|t| t.to_string()).collect()
    })
}

/// Chooses item `index` of the menu of earlier searches.
pub(crate) fn choose_history(panel: &HierarchyPanel, index: isize) {
    if let Some(views) = panel.ivars().views.get() {
        views.history.selectItemAtIndex(index);
    }
    panel.choose_history();
}

/// Clicks row `row`, which opens its place.
pub(crate) fn click(panel: &HierarchyPanel, row: isize) {
    panel.open_row(row);
}
