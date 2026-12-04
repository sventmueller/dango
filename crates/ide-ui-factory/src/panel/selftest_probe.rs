//! The self-test's hooks of `panel.rs`.

use super::*;

use crate::selftest::{PanelRowSeen, PanelSeen};

impl FactoryPanel {
    /// What the panel shows.
    pub(crate) fn seen(&self) -> PanelSeen {
        let list = self.list();
        PanelSeen {
            empty: !self.ui().empty.isHidden(),
            drafts: self
                .ui()
                .drafts
                .arrangedSubviews()
                .iter()
                .filter_map(|view| {
                    view.downcast_ref::<objc2_app_kit::NSButton>()
                        .map(|b| b.title().to_string())
                })
                .collect(),
            lines: list
                .lines()
                .iter()
                .map(|line| match line {
                    Line::Station(station, count) => format!("{} ({count})", crate::model::words::station(*station)),
                    Line::Order(order) => order.title().to_string(),
                })
                .collect(),
        }
    }

    /// What each row of the outline shows, its view made as scrolling it into sight does.
    pub(crate) fn rows_seen(&self) -> Vec<PanelRowSeen> {
        let outline = &self.ui().outline;
        // Out of view the outline waits for the panel to show before it loads the list, as its rows are read here.
        if usize::try_from(outline.numberOfRows()).ok() != Some(self.list().lines().len()) {
            ide_ui_common::panel::reload(outline);
            // SAFETY: `None` stands for the outline's root, which holds every station's row.
            unsafe { outline.expandItem_expandChildren(None, true) };
        }
        (0..outline.numberOfRows())
            .filter_map(|row| outline.viewAtColumn_row_makeIfNecessary(0, row, true))
            .map(|view| {
                let mut seen = PanelRowSeen {
                    texts: Vec::new(),
                    symbols: 0,
                };
                collect(&view, &mut seen);
                seen
            })
            .collect()
    }
}

fn collect(view: &NSView, seen: &mut PanelRowSeen) {
    if let Some(field) = view.downcast_ref::<NSTextField>() {
        seen.texts.push(field.stringValue().to_string());
        return;
    }
    if view.downcast_ref::<NSImageView>().is_some() {
        seen.symbols += 1;
        return;
    }
    for child in view.subviews().iter() {
        collect(&child, seen);
    }
}
