//! The list's rows: what needs the user, a workspace with its place and activity, and the way to a new workspace on
//! a server (E387).

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker};
use objc2_foundation::{NSAttributedString, NSIndexPath, NSMutableAttributedString};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell};
use splat_i18n::t;

use super::WorkspacesController;
use crate::appearance::{cell, coloured, ns, symbol};
use crate::workspaces_model::listing::{Busy, Row, place};

impl WorkspacesController {
    pub(super) fn row(
        &self,
        table: &UITableView,
        path: &NSIndexPath,
        mtm: MainThreadMarker,
    ) -> Retained<UITableViewCell> {
        let row = self.row_at(path);
        if let Some(Row::Lead(item)) = &row {
            return crate::overview::row(table, item, &mut self.ivars().drawn.borrow_mut(), mtm);
        }
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let Some(Row::Workspace(workspace)) = row else {
            content.setText(Some(&ns(t("Arbeitsbereich anlegen …"))));
            content.textProperties().setColor(&UIColor::tintColor());
            symbol(&content, "plus.circle.fill", &UIColor::systemGreenColor());
            return cell(table, &content, false, mtm);
        };
        content.setText(Some(&ns(&workspace.name)));
        let busy = Busy::of(&**self.ivars().shown.borrow(), &workspace.id);
        content.setSecondaryAttributedText(Some(&with_activity(&place(&workspace), busy)));
        let icon = if workspace.remote.is_some() {
            "server.rack"
        } else {
            "folder"
        };
        symbol(&content, icon, &UIColor::tintColor());
        cell(table, &content, true, mtm)
    }
}

/// A workspace's place, followed by how many of its agents are at work, in green, and wait for the user, in red.
fn with_activity(place: &str, busy: Busy) -> Retained<NSAttributedString> {
    let line = NSMutableAttributedString::new();
    line.appendAttributedString(&coloured(place, &UIColor::secondaryLabelColor()));
    let parts = [
        (busy.working, UIColor::systemGreenColor()),
        (busy.waiting, UIColor::systemRedColor()),
    ];
    for (text, colour) in parts {
        if let Some(text) = text {
            line.appendAttributedString(&coloured(" · ", &UIColor::secondaryLabelColor()));
            line.appendAttributedString(&coloured(&text, &colour));
        }
    }
    Retained::into_super(line)
}
