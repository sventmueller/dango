//! The list's rows: what needs the user, a workspace with its place and activity, and the way to a first workspace on
//! a server without any (E387).

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker};
use objc2_foundation::{NSAttributedString, NSDictionary, NSIndexPath, NSInteger, NSMutableAttributedString};
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell};
use splat_i18n::{t, tf};

use super::WorkspacesController;
use crate::look::{cell, ns, symbol};

impl WorkspacesController {
    /// The rows section `section` has after its workspaces: one to make the first, on a server that can.
    pub(super) fn extra_rows(&self, section: NSInteger) -> usize {
        let empty = self.group(section).is_some_and(|(_, workspaces)| workspaces.is_empty());
        usize::from(empty && self.host(section).can(ide_companion::CAN_CREATE))
    }

    pub(super) fn row(
        &self,
        table: &UITableView,
        path: &NSIndexPath,
        mtm: MainThreadMarker,
    ) -> Retained<UITableViewCell> {
        if let Some(item) = self.item(path) {
            return crate::overview::row(table, &item, mtm);
        }
        let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
        let Some(workspace) = self.workspace(path) else {
            content.setText(Some(&ns(t("Arbeitsbereich anlegen …"))));
            content.textProperties().setColor(&UIColor::tintColor());
            symbol(&content, "plus.circle", &UIColor::tintColor());
            return cell(table, &content, false, mtm);
        };
        content.setText(Some(&ns(&workspace.name)));
        let place = match &workspace.remote {
            Some(server) => format!("{server}: {}", workspace.path),
            None => workspace.path.clone(),
        };
        let activity = ide_companion::activity(&**self.ivars().source.borrow(), &workspace.id);
        content.setSecondaryAttributedText(Some(&with_activity(&place, activity)));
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
fn with_activity(place: &str, activity: ide_companion::Activity) -> Retained<NSAttributedString> {
    let line = NSMutableAttributedString::new();
    line.appendAttributedString(&coloured(place, &UIColor::secondaryLabelColor()));
    let working = match activity.working {
        0 => None,
        1 => Some(crate::look::lowercase_first(t("Arbeitet"))),
        n => Some(tf("{} arbeiten", &[&n.to_string()])),
    };
    let waiting = match activity.waiting {
        0 => None,
        1 => Some(crate::look::lowercase_first(t("Wartet"))),
        n => Some(tf("{} warten", &[&n.to_string()])),
    };
    let parts = [
        (working, UIColor::systemGreenColor()),
        (waiting, UIColor::systemRedColor()),
    ];
    for (text, colour) in parts {
        if let Some(text) = text {
            line.appendAttributedString(&coloured(" · ", &UIColor::secondaryLabelColor()));
            line.appendAttributedString(&coloured(&text, &colour));
        }
    }
    Retained::into_super(line)
}

fn coloured(text: &str, colour: &UIColor) -> Retained<NSAttributedString> {
    // SAFETY: the attribute name is an immutable string UIKit exports.
    let key = unsafe { objc2_ui_kit::NSForegroundColorAttributeName };
    let attributes = NSDictionary::from_slices(&[key], &[colour.as_ref() as &AnyObject]);
    // SAFETY: the foreground colour attribute holds a colour, as UIKit expects.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}
