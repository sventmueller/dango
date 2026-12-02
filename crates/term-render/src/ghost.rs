//! The suggestion for the line being typed (E7, F94), drawn faint from the cursor on while the cursor is still where
//! it was made for.

use term_session::{CursorShape, Snapshot};

use crate::palette::Theme;
use crate::render::{Canvas, Face, Fonts, Overlay};

/// How far the suggestion's colour lies from the text's toward the background.
pub const SHARE: f64 = 0.55;

/// The suggestion for the line being typed, from the cursor on; its first character in the background's colour where
/// a block cursor covers it, as the character under the cursor is drawn.
pub(crate) fn paint(canvas: &mut impl Canvas, fonts: &Fonts, theme: &Theme, screen: &Snapshot, overlay: &Overlay) {
    let Some((point, text)) = overlay.ghost else { return };
    if text.is_empty() || screen.display_offset != 0 || screen.cursor.point != point {
        return;
    }
    let m = fonts.metrics;
    let area = m.cell_rect(point, 1);
    let baseline = area.origin.y + m.baseline;
    let faint = theme.palette.foreground.mix(screen.background, SHARE);
    let at = screen.cursor;
    let covered =
        at.visible && !overlay.hide_cursor && overlay.focused && overlay.cursor_on && at.shape == CursorShape::Block;
    let Some(first) = text.chars().next().filter(|_| covered) else {
        canvas.line(text, Face::Regular, area.origin.x, baseline, faint);
        return;
    };
    let split = first.len_utf8();
    canvas.line(
        &text[..split],
        Face::Regular,
        area.origin.x,
        baseline,
        screen.background,
    );
    canvas.line(
        &text[split..],
        Face::Regular,
        area.origin.x + m.cell_width,
        baseline,
        faint,
    );
}

#[cfg(test)]
mod tests {
    use objc2_core_foundation::CGRect;
    use term_session::{Cursor, Damage, InputModes, Point, Rgb};

    use super::*;
    use crate::boxdraw::Pen;
    use crate::render::Stroke;

    /// The lines painted, each with its colour and where it starts.
    #[derive(Default)]
    struct Lines(Vec<(String, f64, Rgb)>);

    impl Canvas for Lines {
        fn fill(&mut self, _: Rgb, _: f64, _: CGRect) {}
        fn glyph(&mut self, _: crate::render::Glyph, _: f64, _: f64, _: Rgb) {}
        fn boxdraw(&mut self, _: char, _: &Pen, _: Rgb) -> bool {
            false
        }
        fn registered(&mut self, _: &term_session::glyph::Glyph, _: CGRect, _: f64, _: Rgb) {}
        fn measure(&mut self, text: &str, _: Face) -> f64 {
            text.len() as f64
        }
        fn line(&mut self, text: &str, _: Face, x: f64, _: f64, color: Rgb) {
            self.0.push((text.to_string(), x, color));
        }
        fn underline(&mut self, _: Stroke, _: CGRect, _: f64, _: Rgb) {}
    }

    fn screen(theme: &Theme, cursor: Point) -> Snapshot {
        Snapshot {
            columns: 20,
            lines: 3,
            rows: vec![Vec::new(); 3],
            cursor: Cursor {
                point: cursor,
                shape: CursorShape::Block,
                visible: true,
                blinking: false,
                wide: false,
            },
            selection: None,
            display_offset: 0,
            history: 0,
            damage: Damage::Full,
            background: theme.palette.background,
            modes: InputModes::default(),
            images: Default::default(),
            glyphs: Default::default(),
            objects: Default::default(),
            camera: Default::default(),
        }
    }

    fn overlay(ghost: Option<(Point, &str)>, focused: bool) -> Overlay<'_> {
        Overlay {
            focused,
            cursor_on: true,
            hide_cursor: false,
            marked: "",
            ghost,
            tint: None,
            final_line: None,
            flash: false,
        }
    }

    fn painted(screen: &Snapshot, overlay: &Overlay) -> Vec<(String, f64, Rgb)> {
        let (fonts, theme) = (Fonts::new(13.0, 2.0), crate::palette::theme(true, false));
        let mut lines = Lines::default();
        paint(&mut lines, &fonts, &theme, screen, overlay);
        lines.0
    }

    #[test]
    fn the_suggestion_is_faint_from_the_cursor_and_its_first_character_hides_under_a_block_cursor() {
        let theme = crate::palette::theme(true, false);
        let at = Point { line: 1, column: 4 };
        let shown = screen(&theme, at);
        let faint = theme.palette.foreground.mix(shown.background, SHARE);
        let unfocused = painted(&shown, &overlay(Some((at, "s -la")), false));
        assert_eq!(unfocused.len(), 1);
        assert_eq!((unfocused[0].0.as_str(), unfocused[0].2), ("s -la", faint));
        let covered = painted(&shown, &overlay(Some((at, "s -la")), true));
        assert_eq!(covered.len(), 2);
        assert_eq!((covered[0].0.as_str(), covered[0].2), ("s", shown.background));
        assert_eq!((covered[1].0.as_str(), covered[1].2), (" -la", faint));
        assert!(covered[1].1 > covered[0].1, "the rest starts a cell later");
    }

    #[test]
    fn nothing_shows_without_a_suggestion_off_the_cursor_or_while_scrolled_back() {
        let theme = crate::palette::theme(true, false);
        let at = Point { line: 1, column: 4 };
        let shown = screen(&theme, at);
        assert!(painted(&shown, &overlay(None, true)).is_empty());
        assert!(painted(&shown, &overlay(Some((at, "")), true)).is_empty());
        let elsewhere = Point { line: 0, column: 0 };
        assert!(painted(&shown, &overlay(Some((elsewhere, "x")), true)).is_empty());
        let mut back = screen(&theme, at);
        back.display_offset = 2;
        assert!(painted(&back, &overlay(Some((at, "x")), true)).is_empty());
    }
}
