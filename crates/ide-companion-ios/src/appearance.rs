//! What the screens share: texts, symbols, colours and the guard around UIKit's calls into the app.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::NonNull;

use block2::RcBlock;
use ide_companion::{Kind, Session, Status, agent_colour, agent_four_colours};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGLineCap, CGLineJoin};
use objc2_foundation::{NSAttributedString, NSBundle, NSDictionary, NSString};
use objc2_ui_kit::{
    UIBezierPath, UIColor, UIFont, UIGraphicsImageRenderer, UIGraphicsImageRendererContext, UIImage,
    UIImageRenderingMode, UIImageSymbolConfiguration, UIImageSymbolScale, UIListContentConfiguration, UITableView,
    UITableViewCell, UITableViewCellAccessoryType, UITableViewCellStyle,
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

/// The language iOS picked for the app's texts, such as `de` or `pt-BR`.
pub(crate) fn language() -> String {
    NSBundle::mainBundle()
        .preferredLocalizations()
        .firstObject()
        .map_or_else(|| "en".to_string(), |l| l.to_string())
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

/// The status as the word after a name or at the head of a second line, such as "läuft", lowercase as a verb there.
pub(crate) fn status_word(status: Status) -> String {
    lowercase_first(status_text(status))
}

pub(crate) fn lowercase_first(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_lowercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(crate) fn status_colour(status: Status) -> Retained<UIColor> {
    match status {
        Status::Running => UIColor::systemGreenColor(),
        Status::Waiting => UIColor::systemOrangeColor(),
        Status::Idle => UIColor::secondaryLabelColor(),
        Status::Failed => UIColor::systemRedColor(),
    }
}

/// The name agent `id` goes by, such as Claude for `claude-acp`.
pub(crate) fn agent_name(id: &str) -> String {
    if id == "opencode" {
        return "OpenCode".into();
    }
    let base = id.strip_suffix("-acp").unwrap_or(id);
    let mut chars = base.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

pub(crate) fn rgb((r, g, b): (u8, u8, u8)) -> Retained<UIColor> {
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

/// The four-coloured symbols drawn so far, by agent, symbol and the body text's size in points.
pub(crate) type Drawn = HashMap<(String, &'static str, u64), Option<Retained<UIImage>>>;

/// Sets `content`'s image to `session`'s symbol: in Google's four colours for its agents, drawn once into `drawn`,
/// else in the agent's colour.
pub(crate) fn session_image(content: &UIListContentConfiguration, session: &Session, drawn: &mut Drawn) {
    let (name, tint) = session_symbol(session);
    let agent = match session.kind {
        Kind::Terminal => None,
        Kind::Agent | Kind::Order => session.agent.as_deref(),
    };
    let four = agent.and_then(|agent| {
        let colours = agent_four_colours(agent)?;
        // SAFETY: the text style is a constant of UIKit.
        let style = unsafe { objc2_ui_kit::UIFontTextStyleBody };
        // SAFETY: reading the size of a font UIKit just made.
        let points = unsafe { UIFont::preferredFontForTextStyle(style).pointSize() };
        drawn
            .entry((agent.to_owned(), name, points.to_bits()))
            .or_insert_with(|| four_coloured(name, colours.map(rgb)))
            .clone()
    });
    match four {
        Some(image) => content.setImage(Some(&image)),
        None => symbol(content, name, &tint),
    }
}

/// Symbol `name` with its left, top, right and bottom quarter in `colours`, as the Mac draws Google's star.
fn four_coloured(name: &str, colours: [Retained<UIColor>; 4]) -> Option<Retained<UIImage>> {
    // SAFETY: the text style is a constant of UIKit.
    let style = unsafe { objc2_ui_kit::UIFontTextStyleBody };
    let config = UIImageSymbolConfiguration::configurationWithTextStyle_scale(style, UIImageSymbolScale::Large);
    let base = UIImage::systemImageNamed_withConfiguration(&ns(name), Some(&config))?;
    // SAFETY: a symbol image has a size.
    let size = unsafe { base.size() };
    let (w, h) = (size.width, size.height);
    let middle = CGPoint { x: w / 2.0, y: h / 2.0 };
    let corners = [
        [CGPoint { x: 0.0, y: 0.0 }, CGPoint { x: 0.0, y: h }],
        [CGPoint { x: 0.0, y: 0.0 }, CGPoint { x: w, y: 0.0 }],
        [CGPoint { x: w, y: 0.0 }, CGPoint { x: w, y: h }],
        [CGPoint { x: 0.0, y: h }, CGPoint { x: w, y: h }],
    ];
    let rect = CGRect {
        origin: CGPoint::ZERO,
        size,
    };
    let quarters: Vec<Retained<UIImage>> = corners
        .into_iter()
        .zip(colours)
        .map(|([a, b], colour)| {
            let tinted = base.imageWithTintColor_renderingMode(&colour, UIImageRenderingMode::AlwaysOriginal);
            draw(size, move || {
                let path = UIBezierPath::bezierPath();
                path.moveToPoint(a);
                path.addLineToPoint(b);
                path.addLineToPoint(middle);
                path.closePath();
                path.addClip();
                tinted.drawInRect(rect);
            })
        })
        .collect();
    let whole = draw(size, move || {
        for quarter in &quarters {
            quarter.drawInRect(rect);
        }
    });
    Some(whole.imageWithRenderingMode(UIImageRenderingMode::AlwaysOriginal))
}

/// Symbol `name` in white on a rounded square of `colour`, as the iPhone's own settings mark their rows.
pub(crate) fn tile(name: &str, colour: Retained<UIColor>) -> Option<Retained<UIImage>> {
    const SIDE: f64 = 29.0;
    const SYMBOL: f64 = 19.0;
    let config = UIImageSymbolConfiguration::configurationWithPointSize_weight(
        15.0,
        objc2_ui_kit::UIImageSymbolWeight::Semibold,
    );
    let symbol = UIImage::systemImageNamed_withConfiguration(&ns(name), Some(&config))?
        .imageWithTintColor_renderingMode(&UIColor::whiteColor(), UIImageRenderingMode::AlwaysOriginal);
    // SAFETY: a symbol image has a size.
    let size = unsafe { symbol.size() };
    let fit = (SYMBOL / size.width.max(size.height)).min(1.0);
    let (w, h) = (size.width * fit, size.height * fit);
    let whole = draw(
        CGSize {
            width: SIDE,
            height: SIDE,
        },
        move || {
            let square = CGRect {
                origin: CGPoint::ZERO,
                size: CGSize {
                    width: SIDE,
                    height: SIDE,
                },
            };
            colour.setFill();
            UIBezierPath::bezierPathWithRoundedRect_cornerRadius(square, 7.0).fill();
            symbol.drawInRect(CGRect {
                origin: CGPoint {
                    x: (SIDE - w) / 2.0,
                    y: (SIDE - h) / 2.0,
                },
                size: CGSize { width: w, height: h },
            });
        },
    );
    Some(whole.imageWithRenderingMode(UIImageRenderingMode::AlwaysOriginal))
}

/// An image of `size` that `paint` draws, at the screen's scale.
fn draw(size: CGSize, paint: impl Fn() + 'static) -> Retained<UIImage> {
    let renderer = UIGraphicsImageRenderer::initWithSize(UIGraphicsImageRenderer::alloc(), size);
    let block = RcBlock::new(move |_: NonNull<UIGraphicsImageRendererContext>| paint());
    // SAFETY: the block is valid for the call, which runs it before returning.
    unsafe { renderer.imageWithActions(RcBlock::as_ptr(&block)) }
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

/// Sets `content`'s image to symbol `name` in `tint`.
pub(crate) fn symbol(content: &UIListContentConfiguration, name: &str, tint: &UIColor) {
    content.setImage(image(name, ROW_POINTS).as_deref());
    content.imageProperties().setTintColor(Some(tint));
}

/// The name of the Git symbol the app draws itself, as the Mac does: a merge of two branches.
pub(crate) const GIT_SYMBOL: &str = "ide.git";

/// The point size a list row's own symbol is drawn at, as large as the SF Symbols beside it look.
const ROW_POINTS: f64 = 20.0;

/// The Git symbol's box at 16 points, as on the Mac.
const GIT_BOX: CGSize = CGSize {
    width: 20.0,
    height: 18.0,
};

/// Symbol `name`: drawn here when it is the app's own, SF Symbols' else; `points` sizes the app's own.
pub(crate) fn image(name: &str, points: f64) -> Option<Retained<UIImage>> {
    if name != GIT_SYMBOL {
        return UIImage::systemImageNamed(&ns(name));
    }
    let size = CGSize {
        width: GIT_BOX.width * points / 16.0,
        height: GIT_BOX.height * points / 16.0,
    };
    let full = size.width / GIT_BOX.width;
    Some(draw(size, move || draw_git(full)).imageWithRenderingMode(UIImageRenderingMode::AlwaysTemplate))
}

/// The Mac's Git symbol (`draw_git` in `ide-ui-common`) with its y axis turned, since UIKit's runs down.
fn draw_git(full: f64) {
    let at = |x: f64, y: f64| CGPoint {
        x: x * full,
        y: (GIT_BOX.height - y) * full,
    };
    let (stem, side, ring, line) = (6.0, 14.0, 1.7, 1.45);
    let low = ring + line / 2.0;
    let high = GIT_BOX.height - low;
    let lines = UIBezierPath::bezierPath();
    lines.moveToPoint(at(stem, high - ring));
    lines.addLineToPoint(at(stem, low + ring));
    lines.moveToPoint(at(side, high - ring));
    lines.addLineToPoint(at(side, 12.15));
    lines.addCurveToPoint_controlPoint1_controlPoint2(at(stem, 6.78), at(side, 9.37), at(stem, 9.56));
    for (x, y) in [(stem, high), (side, high), (stem, low)] {
        let square = CGSize {
            width: 2.0 * ring * full,
            height: 2.0 * ring * full,
        };
        let oval = CGRect {
            origin: at(x - ring, y + ring),
            size: square,
        };
        lines.appendPath(&UIBezierPath::bezierPathWithOvalInRect(oval));
    }
    lines.setLineWidth(line * full);
    lines.setLineJoinStyle(CGLineJoin::Round);
    lines.setLineCapStyle(CGLineCap::Round);
    UIColor::blackColor().setStroke();
    lines.stroke();
}

/// `text` in `colour`, for a line that mixes colours.
pub(crate) fn coloured(text: &str, colour: &UIColor) -> Retained<NSAttributedString> {
    // SAFETY: the attribute name is an immutable string UIKit exports.
    let key = unsafe { objc2_ui_kit::NSForegroundColorAttributeName };
    let attributes = NSDictionary::from_slices(&[key], &[colour.as_ref() as &AnyObject]);
    // SAFETY: the foreground colour attribute holds a colour, as UIKit expects.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}
