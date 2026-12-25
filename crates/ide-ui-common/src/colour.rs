//! Colours that follow the appearance: Splat's four appearances read from AppKit's, colours AppKit resolves anew for
//! each, and an accent that keeps its contrast on light and dark grounds, with Increase Contrast more of it (E66).

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr::NonNull;

use block2::RcBlock;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAccessibilityHighContrastAqua, NSAppearanceNameAccessibilityHighContrastDarkAqua,
    NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSColor,
};
use objc2_foundation::NSArray;
pub use splat_markdown::palette::{Appearance, Rgb};

use crate::{constant, theme};
use ide_core::main_thread::guarded;
use ide_theme::{Rgba, Role};

/// Which of Splat's palettes draws in `appearance`: light or dark, each also in high contrast.
pub fn appearance_of(appearance: &NSAppearance) -> Appearance {
    let names = NSArray::from_slice(&[
        constant!(NSAppearanceNameAqua),
        constant!(NSAppearanceNameDarkAqua),
        constant!(NSAppearanceNameAccessibilityHighContrastAqua),
        constant!(NSAppearanceNameAccessibilityHighContrastDarkAqua),
    ]);
    let best = appearance
        .bestMatchFromAppearancesWithNames(&names)
        .map(|n| n.to_string())
        .unwrap_or_default();
    if best == constant!(NSAppearanceNameAccessibilityHighContrastDarkAqua).to_string() {
        Appearance::DarkHighContrast
    } else if best == constant!(NSAppearanceNameAccessibilityHighContrastAqua).to_string() {
        Appearance::LightHighContrast
    } else if best == constant!(NSAppearanceNameDarkAqua).to_string() {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

fn srgb(c: Rgb) -> Retained<NSColor> {
    NSColor::colorWithSRGBRed_green_blue_alpha(
        f64::from(c.0) / 255.0,
        f64::from(c.1) / 255.0,
        f64::from(c.2) / 255.0,
        1.0,
    )
}

/// A colour that AppKit resolves anew for each appearance, from `pick`.
pub fn dynamic(pick: impl Fn(Appearance) -> Rgb + 'static) -> Retained<NSColor> {
    // The block keeps the fallback alive, so it may hand AppKit the fallback's pointer without retaining it.
    let fallback = NSColor::labelColor();
    let block = RcBlock::new(move |appearance: NonNull<NSAppearance>| -> NonNull<NSColor> {
        guarded(NonNull::from(&*fallback), || {
            // SAFETY: `NonNull` rules out null, and AppKit keeps the appearance alive while it asks for its colour.
            let appearance = unsafe { appearance.as_ref() };
            let pointer = Retained::autorelease_return(srgb(pick(appearance_of(appearance))));
            // SAFETY: `autorelease_return` hands back the pointer of a live object, which is never null.
            unsafe { NonNull::new_unchecked(pointer) }
        })
    });
    // SAFETY: The provider only reads the appearance it is given and returns an autoreleased colour.
    unsafe { NSColor::colorWithName_dynamicProvider(None, &block) }
}

thread_local! {
    static ACCENTS: RefCell<HashMap<Hue, Retained<NSColor>>> = RefCell::new(HashMap::new());
}

/// What an accent is made from.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Hue {
    Fixed(u8, u8, u8),
    /// The colour of things nested this deep.
    Nested(usize),
}

/// Apple's system blue, purple and orange in light mode.
const DEPTHS: [Rgb; 3] = [Rgb(0x00, 0x7A, 0xFF), Rgb(0xAF, 0x52, 0xDE), Rgb(0xFF, 0x95, 0x00)];

/// The text background an accent stands on without a theme, in light and in dark.
const LIGHT_GROUND: Rgb = Rgb(0xFF, 0xFF, 0xFF);
const DARK_GROUND: Rgb = Rgb(0x1E, 0x1E, 0x1E);
/// WCAG's contrast for symbols and borders, and with Increase Contrast the one for text.
const ACCENT_CONTRAST: f64 = 3.0;
const HIGH_CONTRAST: f64 = 4.5;
/// The luminance from which black stands out more than white.
const MIDDLE: f64 = 0.179;
/// In how many steps an accent moves towards black or white.
const MIX_STEPS: i32 = 40;

fn luminance(c: Rgb) -> f64 {
    let channel = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(c.0) + 0.7152 * channel(c.1) + 0.0722 * channel(c.2)
}

fn contrast(a: Rgb, b: Rgb) -> f64 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// `base` mixed towards black or white, whichever is away from `ground`, until it has `wanted` contrast with it.
fn against(base: Rgb, ground: Rgb, wanted: f64) -> Rgb {
    let towards: u8 = if luminance(ground) > MIDDLE { 0 } else { u8::MAX };
    let mix = |v: u8, step: i32| {
        let moved = i32::from(v) + (i32::from(towards) - i32::from(v)) * step / MIX_STEPS;
        u8::try_from(moved).unwrap_or(towards)
    };
    (0..=MIX_STEPS)
        .map(|step| Rgb(mix(base.0, step), mix(base.1, step), mix(base.2, step)))
        .find(|candidate| contrast(*candidate, ground) >= wanted)
        .unwrap_or(Rgb(towards, towards, towards))
}

/// `base`, such as an agent's colour, as an accent: as it is where it stands out enough, else darker on light and
/// lighter on dark grounds, more so with Increase Contrast.
pub fn accent(base: Rgb) -> Retained<NSColor> {
    kept(Hue::Fixed(base.0, base.1, base.2))
}

/// The colour of things nested `depth` deep, such as brackets: the theme's hues in turn, or three of the system's.
pub fn nested(depth: usize) -> Retained<NSColor> {
    kept(Hue::Nested(depth))
}

fn kept(hue: Hue) -> Retained<NSColor> {
    ACCENTS.with(|cache| {
        cache
            .borrow_mut()
            .entry(hue)
            .or_insert_with(|| dynamic(move |appearance| hue.on(appearance)))
            .clone()
    })
}

impl Hue {
    fn base(self) -> Rgb {
        match self {
            Hue::Fixed(red, green, blue) => Rgb(red, green, blue),
            Hue::Nested(depth) => theme::current().map_or(DEPTHS[depth % DEPTHS.len()], |look| {
                let own = &look.theme().accents;
                let roles = [Role::Blue, Role::Purple, Role::Orange];
                let named = own.get(depth % own.len().max(1)).copied();
                rgb(named.unwrap_or_else(|| look.color(roles[depth % roles.len()], false)))
            }),
        }
    }

    fn on(self, appearance: Appearance) -> Rgb {
        let (system, strong) = match appearance {
            Appearance::Light => (LIGHT_GROUND, false),
            Appearance::Dark => (DARK_GROUND, false),
            Appearance::LightHighContrast => (LIGHT_GROUND, true),
            Appearance::DarkHighContrast => (DARK_GROUND, true),
        };
        let ground = theme::color(Role::Editor, strong).map_or(system, rgb);
        against(
            self.base(),
            ground,
            if strong { HIGH_CONTRAST } else { ACCENT_CONTRAST },
        )
    }
}

fn rgb(colour: Rgba) -> Rgb {
    Rgb(colour.r, colour.g, colour.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Claude's terracotta, Gemini's blue, a light yellow and a near black.
    const COLOURS: [Rgb; 4] = [
        crate::style::TERRACOTTA,
        Rgb(0x47, 0x96, 0xE3),
        Rgb(0xF5, 0xC5, 0x18),
        Rgb(0x22, 0x22, 0x22),
    ];

    #[test]
    fn an_accent_keeps_its_contrast_with_the_ground_in_every_appearance() {
        for colour in COLOURS {
            for (ground, wanted) in [
                (LIGHT_GROUND, ACCENT_CONTRAST),
                (DARK_GROUND, ACCENT_CONTRAST),
                (LIGHT_GROUND, HIGH_CONTRAST),
                (DARK_GROUND, HIGH_CONTRAST),
            ] {
                let made = against(colour, ground, wanted);
                assert!(contrast(made, ground) >= wanted, "{colour:?} on {ground:?}");
            }
        }
    }

    #[test]
    fn a_theme_lends_its_hues_and_its_ground() {
        let mut own = ide_theme::Theme::new("own", true);
        own.set(Role::Editor, Rgba::hex(0x10_10_30));
        own.accents = vec![Rgba::hex(0xFF_80_80), Rgba::hex(0x20_20_40)];
        let ground = Rgb(0x10, 0x10, 0x30);
        theme::set(Some(theme::Look::new(own, false)));
        assert_eq!(Hue::Nested(2).on(Appearance::Dark), Rgb(0xFF, 0x80, 0x80));
        assert!(contrast(Hue::Nested(1).on(Appearance::Dark), ground) >= ACCENT_CONTRAST);
        assert!(contrast(Hue::Fixed(0, 0, 0).on(Appearance::Dark), ground) >= ACCENT_CONTRAST);
        theme::set(None);
        assert_eq!(Hue::Nested(3).base(), DEPTHS[0]);
    }

    #[test]
    fn a_colour_that_stands_out_enough_stays_as_it_is() {
        let blue = Rgb(0x47, 0x96, 0xE3);
        assert_eq!(against(blue, LIGHT_GROUND, ACCENT_CONTRAST), blue);
        let terracotta = crate::style::TERRACOTTA;
        assert_eq!(against(terracotta, DARK_GROUND, ACCENT_CONTRAST), terracotta);
    }
}
