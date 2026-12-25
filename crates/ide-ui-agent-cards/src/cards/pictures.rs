//! The pictures a tool returned, as tiles under its card that open large on a click.

use ide_thread::{Picture, ToolCall};
use objc2::rc::Retained;
use objc2_app_kit::NSView;
use splat_i18n::t;

use super::super::{style, ui};
use super::Ctx;

/// The room between two tiles at the default text size.
const GAP: f64 = 6.0;

/// `card` with the pictures of `call` under it.
pub(super) fn under(ctx: &Ctx<'_>, card: Retained<NSView>, call: &ToolCall) -> Retained<NSView> {
    if call.pictures().is_empty() {
        return card;
    }
    let pictures = ctx.inputs.borrow().pictures.clone();
    let count = call.pictures().len();
    let tile = |(at, picture): (usize, &Picture)| {
        let name = if count == 1 {
            t("Bild").to_owned()
        } else {
            format!("{} {}", t("Bild"), at + 1)
        };
        ui::picture_tile(ctx.mtm, picture.data(), &name, None, &pictures)
    };
    let tiles: Vec<Retained<NSView>> = call.pictures().iter().enumerate().map(tile).collect();
    let mut parts = vec![card];
    for line in tiles.chunks(per_line(ctx.width)) {
        let spacer = ui::spacer(ctx.mtm);
        let mut views: Vec<&NSView> = line.iter().map(|tile| &**tile).collect();
        views.push(&spacer);
        parts.push(ui::view(&ui::row(ctx.mtm, GAP, &views)));
    }
    let parts: Vec<&NSView> = parts.iter().map(|part| &**part).collect();
    ui::view(&ui::column(ctx.mtm, GAP, &parts))
}

/// How many tiles fit side by side in `width`.
fn per_line(width: f64) -> usize {
    1 + (2..64)
        .take_while(|&tiles| f64::from(tiles) * (ui::tile() + style::chat(GAP)) - style::chat(GAP) <= width)
        .count()
}

/// How much taller the pictures of `call` make its card at `width`.
pub(super) fn height(call: &ToolCall, width: f64) -> f64 {
    call.pictures().len().div_ceil(per_line(width)) as f64 * (ui::tile() + style::chat(GAP))
}

#[cfg(test)]
mod tests {
    use ide_thread::ToolKind;

    use super::*;

    #[test]
    fn tiles_wrap_where_the_card_is_too_narrow_for_them() {
        let mut call = ToolCall::new("c", "Read", ToolKind::Read);
        assert_eq!(height(&call, 300.0), 0.0);
        let picture = Picture::of(&b"\x89PNG"[..]).unwrap();
        call.set_pictures(vec![picture; 4]);
        assert_eq!(per_line(300.0), 3);
        assert_eq!(height(&call, 300.0), 2.0 * (ui::tile() + GAP));
        assert_eq!(per_line(10.0), 1);
    }
}
