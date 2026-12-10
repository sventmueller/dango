//! The rows of „Braucht dich“ at the top of the first screen (E256): what waits for the user or failed, across every
//! Mac.

use ide_companion::{Attention, Kind};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_ui_kit::{UIColor, UIListContentConfiguration, UITableView, UITableViewCell};
use splat_i18n::{t, tf};

use crate::look::{cell, ns, status_colour, status_text, symbol};

/// The symbol of `item`: its session's kind, or the seal of a pipeline.
fn symbol_of(item: &Attention) -> &'static str {
    match item.session.as_ref().map(|s| s.kind) {
        Some(Kind::Agent) => "sparkle",
        Some(Kind::Order) => "shippingbox.fill",
        Some(Kind::Terminal) => "apple.terminal",
        None => "xmark.seal.fill",
    }
}

fn title_of(item: &Attention) -> String {
    match &item.session {
        Some(session) => session.title.clone(),
        None => match item.workspace.git.as_ref().and_then(|g| g.branch.as_deref()) {
            Some(branch) => tf("Pipeline auf {}", &[branch]),
            None => t("Pipeline").to_owned(),
        },
    }
}

/// The row of `item`: its title, where it is and what it is about, in the colour of where it stands.
pub(crate) fn row(table: &UITableView, item: &Attention, mtm: MainThreadMarker) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(&title_of(item))));
    content.textProperties().setNumberOfLines(2);
    let status = item.status();
    let detail = match &item.session {
        Some(session) => session.detail.clone(),
        None => item.workspace.ci.as_ref().map(|c| c.text.clone()).unwrap_or_default(),
    };
    let is_order = item.session.as_ref().is_some_and(|s| s.kind == Kind::Order);
    let about = if detail.is_empty() {
        status_text(status).to_owned()
    } else if is_order {
        detail
    } else {
        format!("{} · {detail}", status_text(status))
    };
    let place = format!("{} · {}", item.workspace.name, item.workspace.mac);
    content.setSecondaryText(Some(&ns(&format!("{about}\n{place}"))));
    content
        .secondaryTextProperties()
        .setColor(&UIColor::secondaryLabelColor());
    content.secondaryTextProperties().setNumberOfLines(2);
    symbol(&content, symbol_of(item), &status_colour(status));
    cell(table, &content, true, mtm)
}
