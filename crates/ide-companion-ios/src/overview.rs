//! The rows at the top of the first screen, across every Mac: what waits for the user or failed (E256), and what
//! works.

use ide_companion::{Attention, Kind};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSDirectionalEdgeInsets, NSLineBreakMode, UIColor, UILabel, UIListContentConfiguration, UIListContentView,
    UITableView, UITableViewCell, UITableViewCellAccessoryType, UITableViewCellStyle, UIView,
};
use splat_i18n::{t, tf};

use crate::appearance::{Drawn, ns, session_detail, session_image, session_name, status_colour, status_word, symbol};
use crate::view_kit::{Text, activate, label};

pub(crate) fn title_of(item: &Attention) -> String {
    match &item.session {
        Some(session) => session_name(session),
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
        Some(session) => session_detail(session).to_owned(),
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

/// The row of `item` as in the workspace's own list, its title and where it stands in that colour on one line with
/// the symbol of its agent, then where it is on a line of its own.
pub(crate) fn row(
    table: &UITableView,
    item: &Attention,
    drawn: &mut Drawn,
    mtm: MainThreadMarker,
) -> Retained<UITableViewCell> {
    let content = UIListContentConfiguration::subtitleCellConfiguration(mtm);
    content.setText(Some(&ns(&title_of(item))));
    content.textProperties().setNumberOfLines(2);
    content.setSecondaryText(Some(&ns(&about_of(item))));
    let status = content.secondaryTextProperties();
    status.setNumberOfLines(1);
    status.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    status.setColor(&status_colour(item.status()));
    match &item.session {
        Some(session) => session_image(&content, session, drawn),
        None => symbol(&content, "xmark.seal.fill", &UIColor::systemRedColor()),
    }
    let margins = content.directionalLayoutMargins();
    content.setDirectionalLayoutMargins(NSDirectionalEdgeInsets { bottom: GAP, ..margins });
    let (cell, list, place) = parts(table, &content, margins.bottom, mtm);
    list.setConfiguration(&content);
    place.setText(Some(&ns(&place_of(item))));
    // SAFETY: the font is a valid object the label retains.
    unsafe { place.setFont(Some(&status.font())) };
    cell
}

/// The space between the status line and the place below it.
const GAP: f64 = 2.0;

const LIST: isize = 1;
const PLACE: isize = 2;

/// A reused row cell of `table` with its list content and the place label below it, whose bottom keeps `bottom`.
fn parts(
    table: &UITableView,
    content: &UIListContentConfiguration,
    bottom: f64,
    mtm: MainThreadMarker,
) -> (
    Retained<UITableViewCell>,
    Retained<UIListContentView>,
    Retained<UILabel>,
) {
    let id = ns("overview");
    if let Some(cell) = table.dequeueReusableCellWithIdentifier(&id) {
        let found = |tag| cell.contentView().viewWithTag(tag);
        let list = found(LIST).and_then(|v| v.downcast::<UIListContentView>().ok());
        let place = found(PLACE).and_then(|v| v.downcast::<UILabel>().ok());
        if let (Some(list), Some(place)) = (list, place) {
            return (cell, list, place);
        }
    }
    let cell = UITableViewCell::initWithStyle_reuseIdentifier(
        UITableViewCell::alloc(mtm),
        UITableViewCellStyle::Default,
        Some(&id),
    );
    cell.setAccessoryType(UITableViewCellAccessoryType::DisclosureIndicator);
    let list = UIListContentView::initWithConfiguration(UIListContentView::alloc(mtm), content);
    list.setTag(LIST);
    let place = label(mtm, "", &Text::Subheadline.font(), &UIColor::secondaryLabelColor(), 1);
    place.setTag(PLACE);
    place.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let view = cell.contentView();
    for part in [&*list as &UIView, &place] {
        part.setTranslatesAutoresizingMaskIntoConstraints(false);
        view.addSubview(part);
    }
    let mut constraints = vec![
        list.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
        list.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
        list.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
        place.topAnchor().constraintEqualToAnchor(&list.bottomAnchor()),
        place
            .trailingAnchor()
            .constraintEqualToAnchor(&view.layoutMarginsGuide().trailingAnchor()),
        place
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -bottom),
    ];
    if let Some(text) = list.textLayoutGuide() {
        constraints.push(place.leadingAnchor().constraintEqualToAnchor(&text.leadingAnchor()));
    }
    activate(&constraints);
    (cell, list, place)
}
