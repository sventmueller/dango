//! The app's theme over the terminal's own colours (E550).

use ide_terminal_config::theme::{Color, Theme};
use ide_theme::{Rgba, Role};
use ide_ui_common::theme::Look;

/// Gives `chosen` the colours of `look`, with more contrast if `strong`; what a program sets itself stays its own.
pub(crate) fn take(chosen: &mut Theme, look: &Look, strong: bool) {
    let ground = look.theme().ground(Role::TerminalGround);
    let solid = |colour: Rgba| {
        let shown = colour.over(ground);
        Color {
            r: shown.r,
            g: shown.g,
            b: shown.b,
        }
    };
    chosen.background = solid(ground);
    chosen.foreground = solid(look.color(Role::TerminalText, strong));
    chosen.cursor = Some(solid(look.color(Role::Cursor, strong)));
    chosen.cursor_text = None;
    chosen.selection_background = solid(look.theme().color(Role::TextSelection));
    chosen.selection_foreground = None;
    for (index, colour) in chosen.palette.iter_mut().enumerate() {
        *colour = solid(look.theme().ansi(index));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_gives_the_terminal_its_colours() {
        let json = r##"{"themes": [{"name": "Dusk", "appearance": "dark", "style": {
            "terminal.background": "#101018", "terminal.foreground": "#e0e0f0", "terminal.ansi.red": "#ff5060",
            "players": [{"cursor": "#ffcc00", "selection": "#ffffff80"}]}}]}"##;
        let theme = ide_theme::themes(json).expect("a theme").remove(0);
        let mut chosen = Theme::builtin(true, false);
        take(&mut chosen, &Look::new(theme, false), false);
        assert_eq!(chosen.background, Color::hex(0x101018));
        assert_eq!(chosen.foreground, Color::hex(0xE0E0F0));
        assert_eq!(chosen.cursor, Some(Color::hex(0xFFCC00)));
        assert_eq!(chosen.palette[1], Color::hex(0xFF5060));
        assert_eq!(chosen.selection_background, Color::hex(0x88888C));
    }
}
