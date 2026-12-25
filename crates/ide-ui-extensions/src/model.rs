//! What the settings of the look show, without AppKit.

use std::cmp::Reverse;

use ide_theme::{Choice, MOST_TRANSPARENT};

use crate::host::Known;

/// Which rows a choice needs; the others are hidden.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown {
    themed: bool,
    follows: bool,
    /// Whether there is a theme to choose.
    any: bool,
}

impl Shown {
    pub fn of(choice: &Choice, themes: &[Known]) -> Shown {
        Shown {
            themed: choice.themed,
            follows: choice.follow_system,
            any: !themes.is_empty(),
        }
    }

    /// Light, dark or as macOS is: a single theme settles that itself.
    pub fn appearance(self) -> bool {
        !self.themed || self.follows
    }

    /// The one theme for light and dark; without a theme in use, those that can be chosen.
    pub fn single(self) -> bool {
        if self.themed { !self.follows } else { self.any }
    }

    /// The two themes of a pair.
    pub fn pair(self) -> bool {
        self.themed && self.follows
    }

    /// What every theme has: the switch for a pair, and the one that raises faint colours.
    pub fn themed(self) -> bool {
        self.themed
    }
}

/// What keeps the windows from being as translucent as the user asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Limit {
    /// macOS reduces transparency everywhere.
    Reduced,
    /// macOS asks for more contrast.
    Contrast,
    /// The theme's text would no longer be readable beyond this many percent.
    Theme(u8),
}

/// What limits `percent`, with macOS reducing transparency or increasing contrast and a theme readable up to `most`.
pub fn limit(percent: u8, reduced: bool, contrast: bool, most: u8) -> Option<Limit> {
    if percent == 0 {
        None
    } else if reduced {
        Some(Limit::Reduced)
    } else if contrast {
        Some(Limit::Contrast)
    } else {
        (percent > most).then_some(Limit::Theme(most))
    }
}

/// `limits` of the sliders from top to bottom, one that the next slider repeats left to that one.
pub fn said_once(limits: [Option<Limit>; 2]) -> [Option<Limit>; 2] {
    let [first, second] = limits;
    [first.filter(|_| first != second), second]
}

/// The whole percent a slider or a typed number asks for, no further than the slider goes.
pub fn percent(value: f64) -> u8 {
    let bounded = value.round().clamp(0.0, f64::from(MOST_TRANSPARENT));
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "between 0 and the maximum"
    )]
    let whole = bounded as u8;
    whole
}

/// The percent `text` names, with or without its sign; none if it is no number.
pub fn typed_percent(text: &str) -> Option<u8> {
    let number = text.trim().trim_end_matches(['%', '٪']).trim().replace(',', ".");
    number.parse::<f64>().ok().filter(|n| n.is_finite()).map(percent)
}

/// The names a menu of themes offers: those that are `dark` or light, or all, and a chosen one that is missing, so the
/// menu does not claim another is chosen.
pub fn offered(themes: &[Known], dark: Option<bool>, chosen: &str) -> Vec<String> {
    let mut names: Vec<String> = themes
        .iter()
        .filter(|theme| dark.is_none_or(|dark| theme.dark == dark))
        .map(|theme| theme.name.clone())
        .collect();
    if !chosen.is_empty() && !names.iter().any(|name| name == chosen) {
        names.insert(0, chosen.to_owned());
    }
    names
}

/// The theme `choice` asks for that is not among `themes`, as when it was chosen on another Mac.
pub fn missing<'a>(choice: &'a Choice, themes: &[Known]) -> Option<&'a str> {
    let wanted: &[&String] = match (choice.themed, choice.follow_system) {
        (false, _) => &[],
        (true, false) => &[&choice.theme],
        (true, true) => &[&choice.light, &choice.dark],
    };
    wanted
        .iter()
        .find(|name| !name.is_empty() && !themes.iter().any(|theme| theme.name == ***name))
        .map(|name| name.as_str())
}

/// `choice` with themes turned on or off; turned on for the first time it takes the first theme that fits each place.
pub fn themed(mut choice: Choice, on: bool, themes: &[Known], dark_now: bool) -> Choice {
    choice.themed = on;
    if on {
        let first = |dark: bool| {
            themes
                .iter()
                .find(|theme| theme.dark == dark)
                .map(|theme| theme.name.clone())
        };
        if choice.theme.is_empty() {
            choice.theme = first(dark_now).or_else(|| first(!dark_now)).unwrap_or_default();
        }
        choice = paired(choice, themes);
    }
    choice
}

/// `choice` with the theme `name` picked while none was in use: it shows whether macOS is light or dark.
pub fn picked(mut choice: Choice, name: String) -> Choice {
    choice.themed = true;
    choice.follow_system = false;
    choice.theme = name;
    choice
}

/// `choice` with a theme for light and one for dark, where none was chosen yet: the single theme where it fits, else
/// the one whose name is most like it, as the light one of the same family.
pub fn paired(mut choice: Choice, themes: &[Known]) -> Choice {
    let alike = |name: &str| {
        name.chars()
            .zip(choice.theme.chars())
            .take_while(|(a, b)| a == b)
            .count()
    };
    let best = |dark: bool| {
        let fitting = themes.iter().filter(|theme| theme.dark == dark);
        fitting
            .min_by_key(|theme| (theme.name != choice.theme, Reverse(alike(&theme.name))))
            .map(|theme| theme.name.clone())
            .unwrap_or_default()
    };
    let [light, dark] = [false, true].map(best);
    for (place, name) in [(&mut choice.light, light), (&mut choice.dark, dark)] {
        if place.is_empty() {
            *place = name;
        }
    }
    choice
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(name: &str, dark: bool) -> Known {
        Known {
            name: name.into(),
            dark,
        }
    }

    #[test]
    fn a_single_theme_hides_the_appearance_and_a_pair_shows_it() {
        let mut choice = Choice::default();
        let themes = [known("Day", false)];
        let of = |choice: &Choice| Shown::of(choice, &themes);
        choice.themed = true;
        assert!(!of(&choice).appearance() && of(&choice).single());
        choice.follow_system = true;
        assert!(of(&choice).appearance() && of(&choice).pair() && !of(&choice).single());
    }

    #[test]
    fn an_installed_theme_can_be_picked_while_none_is_in_use() {
        let choice = Choice {
            follow_system: true,
            ..Choice::default()
        };
        assert!(!Shown::of(&choice, &[]).single());
        let shown = Shown::of(&choice, &[known("Day", false)]);
        assert!(shown.single() && shown.appearance() && !shown.pair() && !shown.themed());
        let picked = picked(choice, "Day".into());
        assert!(picked.themed && !picked.follow_system && picked.theme == "Day");
    }

    #[test]
    fn only_a_theme_in_use_can_be_missing() {
        let mut choice = Choice {
            theme: "Birch".into(),
            light: "Day".into(),
            dark: "Night".into(),
            ..Choice::default()
        };
        let themes = [known("Day", false)];
        assert_eq!(missing(&choice, &themes), None);
        choice.themed = true;
        assert_eq!(missing(&choice, &themes), Some("Birch"));
        choice.follow_system = true;
        assert_eq!(missing(&choice, &themes), Some("Night"));
    }

    #[test]
    fn macos_comes_before_the_theme_as_the_reason() {
        assert_eq!(limit(50, true, true, 40), Some(Limit::Reduced));
        assert_eq!(limit(50, false, true, 40), Some(Limit::Contrast));
        assert_eq!(limit(50, false, false, 40), Some(Limit::Theme(40)));
        assert_eq!(limit(40, false, false, 40), None);
        assert_eq!(limit(0, true, true, 0), None);
    }

    #[test]
    fn a_reason_both_sliders_share_stands_once() {
        let theme = Some(Limit::Theme(40));
        assert_eq!(said_once([theme, theme]), [None, theme]);
        assert_eq!(said_once([theme, None]), [theme, None]);
        assert_eq!(
            said_once([theme, Some(Limit::Theme(30))]),
            [theme, Some(Limit::Theme(30))]
        );
    }

    #[test]
    fn every_whole_percent_can_be_typed_and_reached() {
        for wanted in 0..=MOST_TRANSPARENT {
            assert_eq!(percent(f64::from(wanted)), wanted);
            assert_eq!(typed_percent(&format!("{wanted} %")), Some(wanted));
        }
        assert_eq!(typed_percent("37,4"), Some(37));
        assert_eq!(typed_percent("-3"), Some(0));
        assert_eq!(typed_percent("250"), Some(MOST_TRANSPARENT));
        assert_eq!(typed_percent("viel"), None);
        assert_eq!(typed_percent("nan"), None);
    }

    #[test]
    fn a_menu_offers_what_fits_and_keeps_a_missing_choice() {
        let themes = [known("Day", false), known("Night", true)];
        assert_eq!(offered(&themes, Some(true), "Night"), ["Night"]);
        assert_eq!(offered(&themes, None, "Gone"), ["Gone", "Day", "Night"]);
        assert_eq!(offered(&themes, None, ""), ["Day", "Night"]);
    }

    #[test]
    fn following_macos_starts_with_the_single_theme_and_its_relative() {
        let themes = [
            known("Alder", false),
            known("Birch Day", false),
            known("Alder Night", true),
            known("Birch Night", true),
        ];
        let single = Choice {
            theme: "Birch Night".into(),
            ..Choice::default()
        };
        let pair = paired(single.clone(), &themes);
        assert_eq!([&*pair.light, &pair.dark], ["Birch Day", "Birch Night"]);
        let kept = paired(
            Choice {
                light: "Alder".into(),
                ..single
            },
            &themes,
        );
        assert_eq!([&*kept.light, &kept.dark], ["Alder", "Birch Night"]);
    }

    #[test]
    fn the_first_theme_that_fits_is_taken_and_a_choice_is_kept() {
        let themes = [known("Day", false), known("Night", true)];
        let first = themed(Choice::default(), true, &themes, true);
        assert_eq!([&*first.theme, &first.light, &first.dark], ["Night", "Day", "Night"]);
        let kept = themed(
            Choice {
                theme: "Mine".into(),
                ..Choice::default()
            },
            true,
            &themes,
            true,
        );
        assert_eq!(kept.theme, "Mine");
        assert_eq!(themed(Choice::default(), true, &themes[..1], true).theme, "Day");
    }
}
