//! The terminal's settings, made from the app's own instead of Tapa's settings file (E199): the text size the editor
//! shares, the font, the cursor, the history, ⌥ as Meta, and Tapa's switches with Tapa's defaults.

use ide_core::settings::{Key, Settings, keys};
use ide_terminal_config::{Config, keys as terminal};

use crate::window::AppContext;

/// Tapa's switches by their path in Tapa's settings file, each with the setting that holds it here.
const SWITCHES: [(&[&str], Key<bool>); 11] = [
    (&["input", "field"], ide_terminal_config::keys::TERMINAL_INPUT_FIELD),
    (&["input", "vim"], ide_terminal_config::keys::TERMINAL_INPUT_VIM),
    (
        &["input", "suggestions"],
        ide_terminal_config::keys::TERMINAL_SUGGESTIONS,
    ),
    (
        &["input", "menu_as_you_type"],
        ide_terminal_config::keys::TERMINAL_MENU_AS_YOU_TYPE,
    ),
    (
        &["input", "highlighting"],
        ide_terminal_config::keys::TERMINAL_HIGHLIGHTING,
    ),
    (
        &["input", "underline_errors"],
        ide_terminal_config::keys::TERMINAL_UNDERLINE_ERRORS,
    ),
    (&["terminal", "blocks"], ide_terminal_config::keys::TERMINAL_BLOCKS),
    (
        &["terminal", "paste_protection"],
        ide_terminal_config::keys::TERMINAL_PASTE_PROTECTION,
    ),
    (
        &["terminal", "copy_on_select"],
        ide_terminal_config::keys::TERMINAL_COPY_ON_SELECT,
    ),
    (&["font", "ligatures"], terminal::TERMINAL_LIGATURES),
    (&["cursor", "blink"], terminal::TERMINAL_CURSOR_BLINK),
];

/// The field of `config` that the switch at `path` sets.
fn switch<'a>(config: &'a mut Config, path: &[&str]) -> Option<&'a mut bool> {
    Some(match path {
        ["input", "field"] => &mut config.input.field,
        ["input", "vim"] => &mut config.input.vim,
        ["input", "suggestions"] => &mut config.input.suggestions,
        ["input", "menu_as_you_type"] => &mut config.input.menu_as_you_type,
        ["input", "highlighting"] => &mut config.input.highlighting,
        ["input", "underline_errors"] => &mut config.input.underline_errors,
        ["terminal", "blocks"] => &mut config.terminal.blocks,
        ["terminal", "paste_protection"] => &mut config.terminal.paste_protection,
        ["terminal", "copy_on_select"] => &mut config.terminal.copy_on_select,
        ["font", "ligatures"] => &mut config.font.ligatures,
        ["cursor", "blink"] => &mut config.cursor.blink,
        _ => return None,
    })
}

/// The terminal's settings as the user's `settings` have them.
pub(super) fn of(settings: &Settings) -> Config {
    let mut config = Config::default();
    config.font.size = settings.get(&keys::FONT_SIZE);
    config.font.family = settings.get(&terminal::TERMINAL_FONT);
    config.font.line_height = terminal::line_height_in_range(settings.get(&terminal::TERMINAL_LINE_HEIGHT));
    config.cursor.style = settings.get(&terminal::TERMINAL_CURSOR);
    config.terminal.scrollback = settings
        .get(&terminal::TERMINAL_SCROLLBACK)
        .min(terminal::MOST_SCROLLBACK);
    config.terminal.option_as_meta = settings.get(&terminal::OPTION_AS_META).0;
    for (path, key) in &SWITCHES {
        if let Some(on) = switch(&mut config, path) {
            *on = settings.get(key);
        }
    }
    config
}

/// Whether the setting `name` changes what the terminals show or do.
fn concerns_terminals(name: &str) -> bool {
    [
        keys::FONT_SIZE.declared(),
        terminal::OPTION_AS_META.declared(),
        terminal::TERMINAL_FONT.declared(),
        terminal::TERMINAL_LINE_HEIGHT.declared(),
        terminal::TERMINAL_CURSOR.declared(),
        terminal::TERMINAL_SCROLLBACK.declared(),
    ]
    .into_iter()
    .chain(SWITCHES.iter().map(|(_, key)| key.declared()))
    .any(|setting| setting.name == name)
}

/// The settings `names` changed, here or through the sync: the open terminals take up those of them they use.
pub(crate) fn settings_changed(cx: &AppContext, names: &[String]) {
    if !names.iter().any(|name| concerns_terminals(name)) {
        return;
    }
    cx.terminals().reload_config();
    for view in ide_ui_terminal::all_views() {
        view.apply_config();
    }
}

/// Switches off the setting that holds Tapa's switch at `path`, as a warning's "do not ask again" asks.
pub(crate) fn switch_off(path: &[&str]) {
    let Some((_, key)) = SWITCHES.iter().find(|(at, _)| *at == path) else {
        return;
    };
    if let Err(error) = Settings::load_user().set(key, &false) {
        crate::diag::report("switching a terminal setting off", error);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_sets_a_field_and_starts_as_in_tapa() {
        for (path, key) in &SWITCHES {
            let mut config = Config::default();
            let field = switch(&mut config, path).map(|on| *on);
            assert_eq!(field, Some(key.default_value()), "{path:?}");
        }
        assert!(switch(&mut Config::default(), &["terminal", "scrollback"]).is_none());
    }

    #[test]
    fn the_font_the_cursor_and_the_history_come_from_the_settings_within_their_range() {
        let dir = ide_core::testing::scratch("terminal-config");
        let path = dir.join("settings.json");
        std::fs::write(
            &path,
            r#"{"terminalFont": "Menlo", "terminalLineHeight": 9, "terminalCursor": "bar", "terminalCursorBlink": false,
                "terminalScrollback": 9000000, "optionAsMeta": "left"}"#,
        )
        .unwrap();
        let config = of(&Settings::load(path));
        assert_eq!(config.font.family, "Menlo");
        assert_eq!(config.font.line_height, terminal::LINE_HEIGHTS.1);
        assert_eq!(config.cursor.style, ide_terminal_config::CursorStyle::Bar);
        assert!(!config.cursor.blink && config.font.ligatures);
        assert_eq!(config.terminal.scrollback, terminal::MOST_SCROLLBACK);
        assert_eq!(config.terminal.option_as_meta, ide_terminal_config::OptionAsMeta::Left);
        assert_eq!(of(&Settings::load(dir.join("none.json"))), Config::default());
    }

    #[test]
    fn the_text_size_and_the_switches_concern_the_terminals() {
        assert!(concerns_terminals("fontSize"));
        assert!(concerns_terminals("optionAsMeta"));
        assert!(concerns_terminals("terminalPasteProtection"));
        for name in [
            "terminalFont",
            "terminalLineHeight",
            "terminalLigatures",
            "terminalCursor",
            "terminalCursorBlink",
        ] {
            assert!(concerns_terminals(name), "{name}");
        }
        assert!(concerns_terminals("terminalScrollback"));
        assert!(!concerns_terminals("minimap"));
    }
}
