//! Reading a theme file: one family with any number of themes, each colour by its dotted name.

use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::Value;

use crate::colour::Rgba;
use crate::role::Role;
use crate::theme::{CodeStyle, Theme};

/// Why a file gave no themes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(pub String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

#[derive(Deserialize)]
struct Family {
    themes: Vec<Entry>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    appearance: String,
    #[serde(default)]
    style: BTreeMap<String, Value>,
}

const ANSI: [&str; 8] = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"];
/// The weight from which text counts as bold.
const BOLD: u64 = 600;

/// The themes in `json`. A colour that cannot be read is left out, so that one mistake does not cost the theme.
pub fn themes(json: &str) -> Result<Vec<Theme>, ReadError> {
    let family: Family = serde_json::from_str(json).map_err(|error| ReadError(error.to_string()))?;
    Ok(family.themes.into_iter().map(theme).collect())
}

fn theme(entry: Entry) -> Theme {
    let style = entry.style;
    let mut theme = Theme::new(entry.name, entry.appearance == "dark");
    theme.translucent = style
        .get("background.appearance")
        .and_then(Value::as_str)
        .is_some_and(|kind| kind == "transparent" || kind == "blurred");
    let colour = |key: &str| style.get(key).and_then(rgba);
    for role in Role::ALL {
        if let Some(found) = role.key().and_then(colour) {
            theme.set(role, found);
        }
    }
    // The app is laid out for one ground behind bars, pages and documents, as macOS has it (E539).
    if colour("editor.background").is_some() {
        let ground = theme.ground(Role::Editor);
        theme.set(Role::Editor, ground);
        theme.set(Role::Window, ground);
    }
    for (at, name) in ANSI.iter().enumerate() {
        theme.ansi[at] = colour(&format!("terminal.ansi.{name}"));
        theme.ansi[at + 8] = colour(&format!("terminal.ansi.bright_{name}"));
    }
    let own = |player: &Value, part: &str| player.get(part).and_then(rgba);
    if let Some(player) = style.get("players").and_then(|list| list.get(0)) {
        for (role, part) in [(Role::Cursor, "cursor"), (Role::TextSelection, "selection")] {
            if let Some(found) = own(player, part) {
                theme.set(role, found);
            }
        }
    }
    if let Some(found) = colour("editor.selection.background") {
        theme.set(Role::TextSelection, found);
    }
    for (role, key) in [
        (Role::Added, "version_control.added"),
        (Role::Modified, "version_control.modified"),
        (Role::Deleted, "version_control.deleted"),
        (Role::Renamed, "version_control.renamed"),
        (Role::Conflict, "version_control.conflict"),
        (Role::Ignored, "version_control.ignored"),
    ] {
        if let Some(found) = colour(key) {
            theme.set(role, found);
        }
    }
    if let Some(list) = style.get("accents").and_then(Value::as_array) {
        theme.accents = list.iter().filter_map(rgba).collect();
    }
    if let Some(syntax) = style.get("syntax").and_then(Value::as_object) {
        theme.code = syntax.iter().map(|(name, value)| (name.clone(), code(value))).collect();
    }
    theme
}

fn rgba(value: &Value) -> Option<Rgba> {
    Rgba::parse(value.as_str()?)
}

fn code(value: &Value) -> CodeStyle {
    let part = |key: &str| value.get(key).and_then(rgba);
    CodeStyle {
        color: part("color"),
        background: part("background_color"),
        bold: value
            .get("font_weight")
            .and_then(Value::as_u64)
            .is_some_and(|w| w >= BOLD),
        italic: value
            .get("font_style")
            .and_then(Value::as_str)
            .is_some_and(|style| style == "italic" || style == "oblique"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_has_the_ground_of_the_documents() {
        let read = |style: &str| {
            let json = format!(r#"{{"themes": [{{"name": "Dusk", "appearance": "dark", "style": {style}}}]}}"#);
            let theme = themes(&json).unwrap().remove(0);
            [Role::Window, Role::Editor].map(|role| theme.color(role))
        };
        let of = |window, editor| {
            read(&format!(
                r#"{{"background": "{window}", "editor.background": "{editor}"}}"#
            ))
        };
        assert_eq!(of("#27273b", "#1e1e2e"), [Rgba::hex(0x1E1E2E); 2]);
        assert_eq!(of("#27273b", "#00000000"), [Rgba::hex(0x27273B); 2]);
        assert_eq!(read(r##"{"background": "#27273b"}"##), [Rgba::hex(0x27273B); 2]);
    }

    const DUSK: &str = r##"{
        "name": "Dusk", "author": "nobody",
        "themes": [{
            "name": "Dusk Dark", "appearance": "dark",
            "style": {
                "background": "#101018", "background.appearance": "blurred", "editor.background": "#0c0c12ff",
                "text": "#e0e0f0", "text.muted": null, "border": "nonsense", "error": "#ff5060",
                "terminal.ansi.red": "#ee4455", "terminal.ansi.bright_blue": "#99bbff",
                "created": "#00ff00", "version_control.added": "#40c060",
                "players": [{"cursor": "#ffcc00", "selection": "#ffcc0040"}, {"cursor": "#000000"}],
                "accents": ["#112233", null, "#445566"],
                "syntax": {
                    "keyword": {"color": "#cc88ff", "font_weight": 700},
                    "comment": {"color": "#667788", "font_style": "italic", "font_weight": null},
                    "comment.doc": {"color": null}
                }
            }
        }, {"name": "Dusk Light", "appearance": "light", "style": {}}]
    }"##;

    #[test]
    fn a_file_gives_each_of_its_themes() {
        let read = themes(DUSK).unwrap();
        assert_eq!(
            read.iter().map(|t| (t.name.as_str(), t.dark)).collect::<Vec<_>>(),
            [("Dusk Dark", true), ("Dusk Light", false)]
        );
        let dark = &read[0];
        assert!(dark.translucent && !read[1].translucent);
        assert_eq!(dark.color(Role::Editor), Rgba::hex(0x0C0C12));
        assert_eq!(dark.color(Role::TextMuted), Rgba::hex(0xE0E0F0));
        assert_eq!(dark.color(Role::Added), Rgba::hex(0x40C060));
        assert_eq!(dark.color(Role::Cursor), Rgba::hex(0xFFCC00));
        assert_eq!(dark.color(Role::TextSelection).a, 0x40);
        assert_eq!(dark.accents.len(), 2);
    }

    #[test]
    fn terminal_colours_fall_back_to_their_normal_form_and_then_to_the_built_in_ones() {
        let read = themes(DUSK).unwrap();
        assert_eq!(read[0].ansi(9), Rgba::hex(0xEE4455));
        assert_eq!(read[0].ansi(12), Rgba::hex(0x99BBFF));
        assert_ne!(read[0].ansi(2), read[1].ansi(2));
    }

    #[test]
    fn code_styles_keep_weight_and_slant() {
        let dark = &themes(DUSK).unwrap()[0];
        assert!(dark.code("keyword.import").is_some_and(|s| s.bold && !s.italic));
        assert!(dark.code("comment").is_some_and(|s| s.italic && !s.bold));
        assert_eq!(dark.code("comment.doc").and_then(|s| s.color), None);
        assert!(dark.has_emphasis() && !themes(DUSK).unwrap()[1].has_emphasis());
    }

    #[test]
    fn what_is_no_theme_file_says_so() {
        for wrong in ["", "[]", "{}", r#"{"themes": [{"name": "x"}]}"#] {
            assert!(themes(wrong).is_err(), "{wrong}");
        }
        assert_eq!(themes(r#"{"themes": []}"#), Ok(Vec::new()));
    }
}
