//! The theme in use as the settings chose it, below everything that paints ([`crate::paint`], E538): its colours, worked
//! out once for the usual and for increased contrast, and the notification that tells views to draw again.

use std::cell::RefCell;
use std::rc::Rc;

use ide_theme::{Area, CodeStyle, Rgba, Role, Theme};
use objc2::MainThreadMarker;
use objc2_foundation::{NSNotificationCenter, NSString};

use objc2_app_kit::{NSApplication, NSView};

use crate::observe::{Observation, observe};

/// The notification that the theme changed.
const CHANGED: &str = "IDEThemeChanged";

/// WCAG's contrast for text, and with Increase Contrast.
const TEXT: f64 = 4.5;
const TEXT_STRONG: f64 = 7.0;
/// WCAG's contrast for symbols and borders of controls, and with Increase Contrast.
const SHAPE: f64 = 3.0;
const SHAPE_STRONG: f64 = 4.5;

/// The grounds text stands on, and the area each belongs to.
const GROUNDS: [(Role, Area); 4] = [
    (Role::Window, Area::Frame),
    (Role::Sidebar, Area::Frame),
    (Role::Editor, Area::Content),
    (Role::Raised, Area::Content),
];

/// The share of the ground that lets the desktop through in each [`Area`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Shares {
    pub frame: f64,
    pub content: f64,
}

impl Shares {
    fn of(self, area: Area) -> f64 {
        match area {
            Area::Frame => self.frame,
            Area::Content => self.content,
        }
    }
}

const TEXTS: [Role; 11] = [
    Role::Text,
    Role::TextMuted,
    Role::TextFaint,
    Role::Placeholder,
    Role::EditorText,
    Role::Link,
    Role::LineNumber,
    Role::LineNumberActive,
    Role::Ignored,
    Role::Gray,
    Role::TerminalText,
];

const SHAPES: [Role; 21] = [
    Role::Accent,
    Role::Icon,
    Role::IconMuted,
    Role::Red,
    Role::Orange,
    Role::Yellow,
    Role::Green,
    Role::Blue,
    Role::Purple,
    Role::Teal,
    Role::Pink,
    Role::Brown,
    Role::Indigo,
    Role::Added,
    Role::Modified,
    Role::Deleted,
    Role::Renamed,
    Role::Conflict,
    Role::BorderFocused,
    Role::Cursor,
    Role::TextDisabled,
];

/// A theme as the app shows it.
#[derive(Debug)]
pub struct Look {
    theme: Theme,
    /// Whether faint text of the theme is raised to a readable contrast (E541).
    raise: bool,
    shares: Shares,
    usual: Vec<Rgba>,
    strong: Vec<Rgba>,
}

impl Look {
    /// `theme`, whose faint text is raised to a readable contrast if `raise`; with Increase Contrast it always is.
    pub fn new(theme: Theme, raise: bool) -> Look {
        Look::through(theme, raise, Shares::default())
    }

    /// As [`Look::new`], in windows that let the desktop through as `shares` says; with Increase Contrast they never
    /// do.
    pub fn through(theme: Theme, raise: bool, shares: Shares) -> Look {
        let usual = if raise {
            table(&theme, TEXT, SHAPE, shares)
        } else {
            Role::ALL.iter().map(|role| theme.color(*role)).collect()
        };
        let strong = table(&theme, TEXT_STRONG, SHAPE_STRONG, Shares::default());
        Look {
            theme,
            raise,
            shares,
            usual,
            strong,
        }
    }

    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The colour of `role`, with more contrast if `strong`.
    pub fn color(&self, role: Role, strong: bool) -> Rgba {
        let table = if strong { &self.strong } else { &self.usual };
        table[role as usize]
    }

    /// How code called `name` looks, its colour raised like other text's.
    pub fn code(&self, name: &str, strong: bool) -> Option<CodeStyle> {
        let style = self.theme.code(name)?;
        let minimum = if strong { TEXT_STRONG } else { TEXT };
        let color = style.color.map(|color| {
            if self.raise || strong {
                color.readable(
                    &self
                        .theme
                        .grounds(Role::Editor, if strong { 0.0 } else { self.shares.content }),
                    minimum,
                )
            } else {
                color
            }
        });
        Some(CodeStyle { color, ..style })
    }
}

fn table(theme: &Theme, text: f64, shape: f64, shares: Shares) -> Vec<Rgba> {
    let grounds: Vec<Rgba> = GROUNDS
        .iter()
        .flat_map(|(role, area)| theme.grounds(*role, shares.of(*area)))
        .collect();
    Role::ALL
        .iter()
        .map(|role| {
            let own = theme.color(*role);
            if TEXTS.contains(role) {
                own.readable(&grounds, text)
            } else if SHAPES.contains(role) {
                own.readable(&grounds, shape)
            } else if *role == Role::TextOnSelected {
                own.readable(&[theme.ground(Role::Selected)], text)
            } else {
                own
            }
        })
        .collect()
}

thread_local! {
    static SHOWN: RefCell<Option<Rc<Look>>> = const { RefCell::new(None) };
}

/// The theme in use; none while the app shows the system's colours.
pub fn current() -> Option<Rc<Look>> {
    SHOWN.with_borrow(Clone::clone)
}

/// The theme's colour for `role`, with more contrast if `strong`; none without a theme.
pub fn color(role: Role, strong: bool) -> Option<Rgba> {
    SHOWN.with_borrow(|look| look.as_ref().map(|look| look.color(role, strong)))
}

/// The theme's accent, darkened until white text on it is readable, with more contrast if `strong`; none without a theme.
pub fn accent_ground(strong: bool) -> Option<Rgba> {
    let minimum = if strong { TEXT_STRONG } else { TEXT };
    color(Role::Accent, strong).map(|accent| accent.readable(&[Rgba::WHITE], minimum))
}

/// Shows the app in `look`, or in the system's colours; the app calls it as it starts and when the settings change.
pub fn set(look: Option<Look>) {
    SHOWN.with_borrow_mut(|shown| *shown = look.map(Rc::new));
    // SAFETY: The app's own notification, posted without an object.
    unsafe { NSNotificationCenter::defaultCenter().postNotificationName_object(&NSString::from_str(CHANGED), None) };
}

/// Has every view of the app draw again and set the colours of its layers anew, as after a change of appearance.
pub fn redraw_all(mtm: MainThreadMarker) {
    for window in &NSApplication::sharedApplication(mtm).windows() {
        let Some(content) = window.contentView() else { continue };
        // SAFETY: The window's frame view, which holds the title bar too, outlives this call like the window.
        redraw(&unsafe { content.superview() }.unwrap_or(content));
    }
}

fn redraw(view: &NSView) {
    view.setNeedsDisplay(true);
    view.viewDidChangeEffectiveAppearance();
    for part in &view.subviews() {
        redraw(&part);
    }
}

/// Calls `then` after every change of the theme for as long as the observation lives.
pub fn on_change(mtm: MainThreadMarker, then: impl Fn() + 'static) -> Observation {
    observe(mtm, &NSString::from_str(CHANGED), None, move |_| then())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pale() -> Theme {
        let mut theme = Theme::new("Pale", false);
        theme.set(Role::Window, Rgba::WHITE);
        theme.set(Role::Text, Rgba::hex(0x202020));
        theme.set(Role::TextFaint, Rgba::hex(0xCCCCCC));
        theme.set(Role::Red, Rgba::hex(0xFFB0B0));
        theme
    }

    #[test]
    fn faint_text_is_raised_only_when_asked() {
        let kept = Look::new(pale(), false);
        assert_eq!(kept.color(Role::TextFaint, false), Rgba::hex(0xCCCCCC));
        let raised = Look::new(pale(), true);
        assert!(raised.color(Role::TextFaint, false).contrast(Rgba::WHITE) >= TEXT);
        assert!(raised.color(Role::Red, false).contrast(Rgba::WHITE) >= SHAPE);
        assert_eq!(raised.color(Role::Text, false), Rgba::hex(0x202020));
    }

    #[test]
    fn white_text_is_readable_on_the_ground_of_a_pale_accent() {
        let mut theme = pale();
        theme.set(Role::Accent, Rgba::hex(0xCBA6F7));
        set(Some(Look::new(theme, false)));
        let grounds = [false, true].map(|strong| accent_ground(strong).unwrap().contrast(Rgba::WHITE));
        set(None);
        assert!(grounds[0] >= TEXT && grounds[1] >= TEXT_STRONG);
        assert_eq!(accent_ground(false), None);
    }

    #[test]
    fn increased_contrast_raises_text_in_any_case() {
        let kept = Look::new(pale(), false);
        assert!(kept.color(Role::TextFaint, true).contrast(Rgba::WHITE) >= TEXT_STRONG);
        assert!(kept.color(Role::Red, true).contrast(Rgba::WHITE) >= SHAPE_STRONG);
    }
}
