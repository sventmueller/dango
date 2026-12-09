//! What the screens share: texts, symbols, colours and the guard around UIKit's calls into the app.

use std::panic::{AssertUnwindSafe, catch_unwind};

use ide_companion::{Kind, Session, Status, agent_colour};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_foundation::{NSBundle, NSString};
use objc2_ui_kit::{
    UIColor, UIImage, UIListContentConfiguration, UITableView, UITableViewCell, UITableViewCellAccessoryType,
    UITableViewCellStyle,
};
use splat_i18n::t;

/// Runs `f` for a call from UIKit, giving `fallback` instead of letting a panic unwind into Objective-C.
pub(crate) fn guarded<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

pub(crate) fn ns(s: &str) -> Retained<NSString> {
    NSString::from_str(s)
}

/// The interface texts in the language iOS picks from the bundle's `.lproj` folders.
pub(crate) fn install_texts() {
    let strings = NSBundle::mainBundle()
        .pathForResource_ofType(Some(&ns("Localizable")), Some(&ns("strings")))
        .and_then(|p| std::fs::read_to_string(p.to_string()).ok())
        .unwrap_or_default();
    splat_i18n::install(&strings);
}

pub(crate) fn kind_title(kind: Kind) -> &'static str {
    match kind {
        Kind::Terminal => t("Terminal"),
        Kind::Agent => t("Agenten"),
        Kind::Order => t("Aufträge"),
    }
}

pub(crate) fn status_text(status: Status) -> &'static str {
    match status {
        Status::Running => t("Läuft"),
        Status::Waiting => t("Wartet"),
        Status::Idle => t("Bereit"),
        Status::Failed => t("Fehlgeschlagen"),
    }
}

pub(crate) fn status_colour(status: Status) -> Retained<UIColor> {
    match status {
        Status::Running => UIColor::systemGreenColor(),
        Status::Waiting => UIColor::systemOrangeColor(),
        Status::Idle => UIColor::secondaryLabelColor(),
        Status::Failed => UIColor::systemRedColor(),
    }
}

fn rgb((r, g, b): (u8, u8, u8)) -> Retained<UIColor> {
    UIColor::colorWithRed_green_blue_alpha(f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0, 1.0)
}

/// The symbol a session's row shows: a terminal's prompt, or the sparkle of an agent thread and the shipping box of
/// an order in the agent's colour.
pub(crate) fn session_symbol(session: &Session) -> (&'static str, Retained<UIColor>) {
    let tint = session.agent.as_deref().and_then(agent_colour).map(rgb);
    match session.kind {
        Kind::Terminal => ("apple.terminal", UIColor::labelColor()),
        Kind::Agent => ("sparkle", tint.unwrap_or_else(UIColor::tintColor)),
        Kind::Order => ("shippingbox", tint.unwrap_or_else(UIColor::tintColor)),
    }
}

/// A reused cell of `table` with the list look `content` and a disclosure arrow when `opens` is set.
pub(crate) fn cell(
    table: &UITableView,
    content: &UIListContentConfiguration,
    opens: bool,
    mtm: MainThreadMarker,
) -> Retained<UITableViewCell> {
    let id = ns(if opens { "opens" } else { "plain" });
    let cell = table.dequeueReusableCellWithIdentifier(&id).unwrap_or_else(|| {
        UITableViewCell::initWithStyle_reuseIdentifier(
            UITableViewCell::alloc(mtm),
            UITableViewCellStyle::Default,
            Some(&id),
        )
    });
    cell.setContentConfiguration(Some(ProtocolObject::from_ref(content)));
    cell.setAccessoryType(if opens {
        UITableViewCellAccessoryType::DisclosureIndicator
    } else {
        UITableViewCellAccessoryType::None
    });
    cell
}

/// Sets `content`'s image to SF Symbol `name` in `tint`.
pub(crate) fn symbol(content: &UIListContentConfiguration, name: &str, tint: &UIColor) {
    content.setImage(UIImage::systemImageNamed(&ns(name)).as_deref());
    content.imageProperties().setTintColor(Some(tint));
}
