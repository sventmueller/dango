//! What a translucent window shows of the desktop: the system's blurred material under a coat of the theme's colour.

use crate::choice::{Area, MOST_TRANSPARENT};
use crate::colour::Rgba;
use crate::role::Role;
use crate::theme::Theme;

/// The material `UnderWindowBackground` over a black and over a white desktop, measured on macOS 27 in both appearances
/// (stage 0a in docs/phase-37.md); every desktop lies between the two.
const DARK_MATERIAL: [Rgba; 2] = [Rgba::hex(0x2A282A), Rgba::hex(0x575557)];
const LIGHT_MATERIAL: [Rgba; 2] = [Rgba::hex(0xCDCCCC), Rgba::hex(0xE6E4E5)];

/// WCAG's contrast for text.
const TEXT: f64 = 4.5;

impl Theme {
    /// `role`'s ground as it shows over the darkest and the lightest desktop while the share `share` of it is gone.
    pub fn grounds(&self, role: Role, share: f64) -> [Rgba; 2] {
        let material = if self.dark { DARK_MATERIAL } else { LIGHT_MATERIAL };
        material.map(|behind| self.ground(role).mix(behind, share.clamp(0.0, 1.0)))
    }

    /// The highest transparency of `area` in percent at which its running text stays readable over every desktop.
    pub fn most_transparent(&self, area: Area) -> u8 {
        let pairs = match area {
            Area::Frame => [(Role::Text, Role::Sidebar), (Role::Text, Role::Window)],
            Area::Content => [(Role::Text, Role::Editor), (Role::EditorText, Role::Editor)],
        };
        let readable = |percent: &u8| {
            let share = f64::from(*percent) / 100.0;
            pairs.iter().all(|(text, ground)| {
                let grounds = self.grounds(*ground, share);
                grounds.iter().all(|shown| self.color(*text).contrast(*shown) >= TEXT)
            })
        };
        (0..=MOST_TRANSPARENT).rev().find(readable).unwrap_or(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn theme(dark: bool, ground: u32, text: u32) -> Theme {
        let mut theme = Theme::new("t", dark);
        theme.set(Role::Window, Rgba::hex(ground));
        theme.set(Role::Text, Rgba::hex(text));
        theme
    }

    #[test]
    fn strong_text_allows_the_whole_range_and_weak_text_less() {
        assert_eq!(
            theme(true, 0x1E1E2E, 0xCDD6F4).most_transparent(Area::Frame),
            MOST_TRANSPARENT
        );
        let weak = theme(true, 0x101010, 0x909090).most_transparent(Area::Frame);
        assert!((1..MOST_TRANSPARENT).contains(&weak), "{weak}");
        assert_eq!(theme(true, 0x202020, 0x404040).most_transparent(Area::Frame), 0);
    }

    #[test]
    fn faint_code_limits_the_content_only() {
        let mut theme = theme(true, 0x1E1E2E, 0xCDD6F4);
        theme.set(Role::EditorText, Rgba::hex(0x808080));
        assert_eq!(theme.most_transparent(Area::Frame), MOST_TRANSPARENT);
        assert!(theme.most_transparent(Area::Content) < MOST_TRANSPARENT);
    }

    #[test]
    fn one_percent_more_would_be_too_much() {
        let theme = theme(true, 0x101010, 0x909090);
        let most = f64::from(theme.most_transparent(Area::Frame));
        let least = |percent: f64| {
            let shown = theme.grounds(Role::Window, percent / 100.0);
            shown
                .iter()
                .map(|g| theme.color(Role::Text).contrast(*g))
                .fold(f64::INFINITY, f64::min)
        };
        assert!(least(most) >= TEXT && least(most + 1.0) < TEXT);
    }

    #[test]
    fn an_opaque_ground_shows_nothing_of_the_desktop() {
        let theme = theme(false, 0xEFF1F5, 0x4C4F69);
        assert_eq!(theme.grounds(Role::Window, 0.0), [Rgba::hex(0xEFF1F5); 2]);
    }
}
