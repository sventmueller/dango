//! What the Terminal page's menus offer: the fonts, the cursor's shapes, the lengths of the history and the ⌥ keys.

use ide_terminal_config::{CursorStyle, OptionAsMeta};
use splat_i18n::t;

/// The cursor's shapes with their titles, in the menu's order.
pub fn cursors() -> [(CursorStyle, &'static str); 3] {
    [
        (CursorStyle::Block, t("Block")),
        (CursorStyle::Bar, t("Strich")),
        (CursorStyle::Underline, t("Unterstrich")),
    ]
}

/// The ⌥ keys that can be Meta with their titles, in the menu's order.
pub fn metas() -> [(OptionAsMeta, &'static str); 4] {
    [
        (OptionAsMeta::None, t("Keine")),
        (OptionAsMeta::Left, t("Linke")),
        (OptionAsMeta::Right, t("Rechte")),
        (OptionAsMeta::Both, t("Beide")),
    ]
}

const HISTORIES: [usize; 5] = [1_000, 5_000, 10_000, 50_000, 100_000];

/// The lengths of the history the menu offers, `current` among them.
pub fn histories(current: usize) -> Vec<usize> {
    let mut lengths = HISTORIES.to_vec();
    if let Err(place) = lengths.binary_search(&current) {
        lengths.insert(place, current);
    }
    lengths
}

/// The font families the menu offers: the `installed` ones and `current`, which may not be on this Mac.
pub fn families(mut installed: Vec<String>, current: &str) -> Vec<String> {
    if !installed.iter().any(|family| family == current) {
        installed.push(current.to_string());
        installed.sort_by_key(|family| family.to_lowercase());
    }
    installed
}

/// `number` with `separator` between its thousands.
pub fn grouped(number: usize, separator: &str) -> String {
    let digits = number.to_string();
    let mut text = String::new();
    for (n, digit) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n).is_multiple_of(3) {
            text.push_str(separator);
        }
        text.push(digit);
    }
    text
}

/// The line height `height` with one decimal after `separator`.
pub fn line_height_text(height: f64, separator: &str) -> String {
    format!("{height:.1}").replace('.', separator)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_length_from_the_file_joins_the_menu_in_its_place() {
        assert_eq!(histories(10_000), HISTORIES);
        assert_eq!(histories(20_000), [1_000, 5_000, 10_000, 20_000, 50_000, 100_000]);
        assert_eq!(histories(0)[0], 0);
    }

    #[test]
    fn a_font_this_mac_lacks_stays_in_the_menu() {
        let installed = || vec!["Menlo".to_string(), "SF Mono".to_string()];
        assert_eq!(families(installed(), "Menlo"), ["Menlo", "SF Mono"]);
        assert_eq!(families(installed(), "Monaspace"), ["Menlo", "Monaspace", "SF Mono"]);
    }

    #[test]
    fn numbers_read_as_the_region_writes_them() {
        assert_eq!(grouped(100_000, "."), "100.000");
        assert_eq!(grouped(1_000, ","), "1,000");
        assert_eq!(grouped(0, "."), "0");
        assert_eq!(line_height_text(1.25, ","), "1,2");
        assert_eq!(line_height_text(1.0, "."), "1.0");
    }
}
