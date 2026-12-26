//! The first section of a workspace's sessions: its project's Git, CI and files, each opening a screen of its own.

use ide_companion::Workspace;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell, UIViewController};

use crate::appearance::{cell, ns, symbol};
use crate::screen::ci_symbol;
use crate::sessions_model::project::{Place, Row};
use crate::{ci, files, git};

pub(crate) fn cell_of(table: &UITableView, row: &Row, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(row.title)));
    content.setSecondaryText(row.subtitle.as_deref().map(ns).as_deref());
    // The CI's line says how something went, so it takes the run's colour.
    let (image, tint, subtitle) = match row.place {
        Place::Git => (crate::appearance::GIT_SYMBOL, UIColor::systemOrangeColor(), None),
        Place::Ci(status, end) => {
            let (_, tint) = ci_symbol(status, end);
            ("gearshape.2", tint.clone(), Some(tint))
        }
        Place::Files => ("folder", UIColor::tintColor(), None),
    };
    let colour = subtitle.unwrap_or_else(UIColor::secondaryLabelColor);
    content.secondaryTextProperties().setColor(&colour);
    symbol(&content, image, &tint);
    cell(table, &content, true, mtm)
}

/// The screen of `place` in `workspace`, opening `then` below it once read.
pub(crate) fn screen(
    mtm: MainThreadMarker,
    place: Place,
    workspace: &Workspace,
    demo: bool,
    then: Option<&str>,
) -> Retained<UIViewController> {
    let list = match place {
        Place::Git => git::controller(mtm, workspace, demo, then),
        Place::Ci(..) => ci::controller(mtm, workspace, demo, then),
        Place::Files => files::controller(mtm, workspace, demo, then),
    };
    list.into_super().into_super()
}
