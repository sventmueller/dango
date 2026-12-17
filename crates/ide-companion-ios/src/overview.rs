//! The rows at the top of the first screen, across every Mac: what waits for the user or failed (E256), and what
//! works.

use ide_companion::{Attention, Kind};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_foundation::NSMutableAttributedString;
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell};
use splat_i18n::{t, tf};

use crate::look::{Drawn, cell, coloured, ns, session_image, status_colour, status_word, symbol};

pub(crate) fn title_of(item: &Attention) -> String {
    match &item.session {
        Some(session) => session.title.clone(),
        None => match item.workspace.git.as_ref().and_then(|g| g.branch.as_deref()) {
            Some(branch) => tf("Pipeline auf {}", &[branch]),
            None => t("Pipeline").to_owned(),
        },
    }
}

/// Where `item` stands and what it is about; an order's own detail says where it stands.
pub(crate) fn about_of(item: &Attention) -> String {
    let status = item.status();
    let detail = match &item.session {
        Some(session) => session.detail.clone(),
        None => item.workspace.ci.as_ref().map(|c| c.text.clone()).unwrap_or_default(),
    };
    let is_order = item.session.as_ref().is_some_and(|s| s.kind == Kind::Order);
    if detail.is_empty() {
        status_word(status)
    } else if is_order {
        detail
    } else {
        format!("{} · {detail}", status_word(status))
    }
}

/// The workspace of `item` and its Mac.
pub(crate) fn place_of(item: &Attention) -> String {
    format!("{} · {}", item.workspace.name, item.workspace.mac)
}

/// The row of `item`: its title, where it stands in that colour and what it is about, then where it is, with the
/// symbol of its agent as in the workspace's own list.
pub(crate) fn row(
    table: &UITableView,
    item: &Attention,
    drawn: &mut Drawn,
    mtm: MainThreadMarker,
) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(&title_of(item))));
    content.textProperties().setNumberOfLines(2);
    let lines = NSMutableAttributedString::new();
    lines.appendAttributedString(&coloured(&about_of(item), &status_colour(item.status())));
    lines.appendAttributedString(&coloured(
        &format!("\n{}", place_of(item)),
        &UIColor::secondaryLabelColor(),
    ));
    content.setSecondaryAttributedText(Some(&lines));
    content.secondaryTextProperties().setNumberOfLines(3);
    match &item.session {
        Some(session) => session_image(&content, session, drawn),
        None => symbol(&content, "xmark.seal.fill", &UIColor::systemRedColor()),
    }
    cell(table, &content, true, mtm)
}
