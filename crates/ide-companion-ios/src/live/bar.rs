//! The bar over the keyboard (E503): Up and Down in place, the keys of the program in front beside them, and at the
//! end the field for longer texts and the keyboard. While the keyboard is away it shows a few large keys instead.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use objc2::rc::Retained;
use objc2::runtime::AnyClass;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_ui_kit::{
    NSObjectUIAccessibility, UIBlurEffect, UIBlurEffectStyle, UIButton, UIButtonConfiguration,
    UIButtonConfigurationCornerStyle, UIColor, UIControlEvents, UIGlassEffect, UIGlassEffectStyle, UIImage,
    UILayoutConstraintAxis, UIScrollView, UIStackView, UIStackViewAlignment, UIStackViewDistribution, UIView,
    UIVisualEffect, UIVisualEffectView,
};
use splat_i18n::t;

use super::frames::Program;
use super::keys::{AWAY, BarKey, COMMANDS, FIXED, keys_for};
use crate::appearance::ns;
use crate::screen::action;
use crate::view_kit::{activate, round, stack};

/// The least side of a key, as Apple asks of what a finger hits.
const SIDE: f64 = 44.0;
/// How long a key is held before it repeats, and how often it then does.
const HOLD: Duration = Duration::from_millis(400);
const REPEAT: Duration = Duration::from_millis(70);

/// Which keys the bar shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Layout {
    /// All of the program's, over the keyboard.
    Typing,
    /// A few large ones and the keyboard's.
    Away,
    /// What goes as a command where nothing streams: the large ones and those with a name.
    Commands,
    /// Ctrl-C alone, for a Mac that takes no keys.
    Interrupt,
}

/// What the bar asks of the screen.
#[derive(Clone, Copy)]
pub(super) enum Pressed {
    Key(BarKey),
    /// The field for a longer text.
    Write,
    /// Shows the keyboard or puts it away.
    Keyboard,
}

type Press = Rc<dyn Fn(Pressed)>;

pub(super) struct Bar {
    pub(super) root: Retained<UIStackView>,
    scroll: Retained<UIScrollView>,
    /// The glass the scrolling keys lie on.
    sliding: Retained<UIView>,
    keys: Retained<UIStackView>,
    fixed: Retained<UIStackView>,
    /// The glass the large keys lie on.
    away: Retained<UIView>,
    /// Takes the room the keys leave.
    rest: Retained<UIView>,
    /// The glass of the keys that stay in place.
    held: Retained<UIView>,
    keyboard: Retained<UIButton>,
    program: Cell<Program>,
    layout: Cell<Option<Layout>>,
    control: RefCell<Option<Retained<UIButton>>>,
    press: Press,
}

impl Bar {
    pub(super) fn new(mtm: MainThreadMarker, press: impl Fn(Pressed) + 'static) -> Bar {
        let press: Press = Rc::new(press);
        let row = |spacing| {
            stack(
                mtm,
                &[],
                UILayoutConstraintAxis::Horizontal,
                spacing,
                UIStackViewAlignment::Center,
            )
        };
        let (fixed, keys, away) = (row(0.0), row(0.0), row(0.0));
        for key in FIXED {
            fixed.addArrangedSubview(&key_button(mtm, key, &press));
        }
        for key in AWAY {
            away.addArrangedSubview(&key_button(mtm, key, &press));
        }
        away.setDistribution(UIStackViewDistribution::FillEqually);
        let scroll = UIScrollView::new(mtm);
        scroll.setShowsHorizontalScrollIndicator(false);
        keys.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.addSubview(&keys);
        let (content, frame) = (scroll.contentLayoutGuide(), scroll.frameLayoutGuide());
        let write = plain(mtm, "square.and.pencil", t("Text schreiben"), &press, Pressed::Write);
        let keyboard = plain(mtm, "keyboard", t("Tastatur"), &press, Pressed::Keyboard);
        let end = row(0.0);
        end.addArrangedSubview(&fixed);
        end.addArrangedSubview(&keyboard);
        let (writing, away, sliding, held) = (
            glass(mtm, &write),
            glass(mtm, &away),
            glass(mtm, &scroll),
            glass(mtm, &end),
        );
        let rest = UIView::new(mtm);
        let parts: [&UIView; 5] = [&writing, &away, &sliding, &rest, &held];
        let root = stack(
            mtm,
            &parts,
            UILayoutConstraintAxis::Horizontal,
            6.0,
            UIStackViewAlignment::Center,
        );
        root.setLayoutMarginsRelativeArrangement(true);
        root.setDirectionalLayoutMargins(objc2_ui_kit::NSDirectionalEdgeInsets {
            top: 4.0,
            leading: 8.0,
            bottom: 4.0,
            trailing: 8.0,
        });
        let natural = (scroll.widthAnchor()).constraintEqualToAnchor(&keys.widthAnchor());
        natural.setPriority(700.0);
        activate(&[
            natural,
            (scroll.widthAnchor()).constraintLessThanOrEqualToAnchor(&keys.widthAnchor()),
            keys.topAnchor().constraintEqualToAnchor(&content.topAnchor()),
            keys.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
            keys.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            keys.trailingAnchor().constraintEqualToAnchor(&content.trailingAnchor()),
            keys.heightAnchor().constraintEqualToAnchor(&frame.heightAnchor()),
            scroll.heightAnchor().constraintEqualToConstant(SIDE),
        ]);
        let bar = Bar {
            root,
            scroll,
            sliding,
            keys,
            fixed,
            away,
            rest,
            held,
            keyboard,
            program: Cell::new(Program::Other),
            layout: Cell::new(None),
            control: RefCell::new(None),
            press,
        };
        bar.show(Program::Other, Layout::Away);
        bar
    }

    /// Offers the keys of `program` in `layout`.
    pub(super) fn show(&self, program: Program, layout: Layout) {
        let same = self.program.replace(program) == program;
        if self.layout.replace(Some(layout)) == Some(layout) && same {
            return;
        }
        let typing = layout == Layout::Typing;
        self.fixed.setHidden(!typing);
        self.sliding.setHidden(layout == Layout::Away);
        self.rest.setHidden(layout == Layout::Away);
        self.away.setHidden(!matches!(layout, Layout::Away | Layout::Commands));
        self.held.setHidden(!matches!(layout, Layout::Away | Layout::Typing));
        let name = if typing {
            "keyboard.chevron.compact.down"
        } else {
            "keyboard"
        };
        if let Some(look) = self.keyboard.configuration() {
            look.setImage(UIImage::systemImageNamed(&ns(name)).as_deref());
            self.keyboard.setConfiguration(Some(&look));
        }
        for old in self.keys.arrangedSubviews() {
            old.removeFromSuperview();
        }
        let mtm = self.keys.mtm();
        self.control.replace(None);
        let keys = match layout {
            Layout::Typing | Layout::Away => keys_for(program),
            Layout::Commands => &COMMANDS,
            Layout::Interrupt => &[BarKey::Interrupt],
        };
        for &key in keys {
            let button = key_button(mtm, key, &self.press);
            self.keys.addArrangedSubview(&button);
            if key == BarKey::Control {
                self.control.replace(Some(button));
            }
        }
        self.scroll
            .setContentOffset(objc2_core_foundation::CGPoint::new(0.0, 0.0));
    }

    /// Marks Ctrl as held for the next key.
    pub(super) fn set_control(&self, held: bool) {
        if let Some(button) = &*self.control.borrow() {
            button.setSelected(held);
            if let Some(look) = button.configuration() {
                let fill = if held {
                    UIColor::tintColor()
                } else {
                    UIColor::clearColor()
                };
                let text = if held {
                    UIColor::whiteColor()
                } else {
                    UIColor::labelColor()
                };
                look.setBaseBackgroundColor(Some(&fill));
                look.setBaseForegroundColor(Some(&text));
                button.setConfiguration(Some(&look));
            }
        }
    }
}

/// What `key` shows, a symbol or a word, and how it is read out.
fn face(key: BarKey) -> (Option<&'static str>, String, String) {
    let (symbol, said) = match key {
        BarKey::Up => ("arrow.up", t("Pfeil nach oben")),
        BarKey::Down => ("arrow.down", t("Pfeil nach unten")),
        BarKey::Left => ("arrow.left", t("Pfeil nach links")),
        BarKey::Right => ("arrow.right", t("Pfeil nach rechts")),
        BarKey::Enter => ("return", t("Eingabetaste")),
        BarKey::PageUp => ("arrow.up.to.line", t("Seite nach oben")),
        BarKey::PageDown => ("arrow.down.to.line", t("Seite nach unten")),
        BarKey::NewLine => return (None, "⇧⏎".into(), t("Neue Zeile").to_owned()),
        BarKey::Tab => ("arrow.right.to.line", t("Tabulator")),
        BarKey::BackTab => ("arrow.left.to.line", t("Umschalt-Tabulator")),
        BarKey::Escape => ("escape", "Escape"),
        BarKey::Control => ("control", "Control"),
        BarKey::Interrupt => return (None, "^C".into(), t("Abbrechen (Ctrl-C)").to_owned()),
        BarKey::Controlled(c) => return (None, format!("^{c}"), format!("Control {c}")),
        BarKey::Char(c) => return (None, c.to_string(), c.to_string()),
    };
    (Some(symbol), String::new(), said.to_owned())
}

fn key_button(mtm: MainThreadMarker, key: BarKey, press: &Press) -> Retained<UIButton> {
    let (symbol, word, said) = face(key);
    let look = UIButtonConfiguration::filledButtonConfiguration(mtm);
    look.setBaseBackgroundColor(Some(&UIColor::clearColor()));
    look.setBaseForegroundColor(Some(&UIColor::labelColor()));
    look.setCornerStyle(UIButtonConfigurationCornerStyle::Capsule);
    look.setContentInsets(objc2_ui_kit::NSDirectionalEdgeInsets {
        top: 0.0,
        leading: 8.0,
        bottom: 0.0,
        trailing: 8.0,
    });
    match symbol {
        Some(symbol) => look.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref()),
        None => look.setTitle(Some(&ns(&word))),
    }
    let button = UIButton::buttonWithConfiguration_primaryAction(&look, None);
    button.setAccessibilityLabel(Some(&ns(&said)), mtm);
    activate(&[
        button.heightAnchor().constraintEqualToConstant(SIDE),
        button.widthAnchor().constraintGreaterThanOrEqualToConstant(SIDE),
    ]);
    let send = Rc::clone(press);
    if !key.repeats() {
        button.addAction_forControlEvents(
            &action(mtm, "", None, move || send(Pressed::Key(key))),
            UIControlEvents::TouchUpInside,
        );
        return button;
    }
    // Counts the touches, so the clock of one that ended stops.
    let touch = Rc::new(Cell::new(0_u64));
    let (down, up) = (Rc::clone(&touch), touch);
    button.addAction_forControlEvents(
        &action(mtm, "", None, move || {
            down.set(down.get() + 1);
            send(Pressed::Key(key));
            repeat(mtm, HOLD, (Rc::clone(&down), down.get()), (Rc::clone(&send), key));
        }),
        UIControlEvents::TouchDown,
    );
    button.addAction_forControlEvents(
        &action(mtm, "", None, move || up.set(up.get() + 1)),
        UIControlEvents(
            UIControlEvents::TouchUpInside.0 | UIControlEvents::TouchUpOutside.0 | UIControlEvents::TouchCancel.0,
        ),
    );
    button
}

/// Presses `key` again after `pause` and from then on, while touch `round` lasts.
fn repeat(mtm: MainThreadMarker, pause: Duration, (touch, round): (Rc<Cell<u64>>, u64), (send, key): (Press, BarKey)) {
    crate::later::after(mtm, pause, move |mtm| {
        if touch.get() == round {
            send(Pressed::Key(key));
            repeat(mtm, REPEAT, (touch, round), (send, key));
        }
    });
}

/// `content` on a capsule of glass, or of blur before iOS 26.
fn glass(mtm: MainThreadMarker, content: &UIView) -> Retained<UIView> {
    let effect: Retained<UIVisualEffect> = if AnyClass::get(c"UIGlassEffect").is_some() {
        let glass = UIGlassEffect::effectWithStyle(UIGlassEffectStyle::Regular, mtm);
        glass.setInteractive(true);
        glass.into_super()
    } else {
        UIBlurEffect::effectWithStyle(UIBlurEffectStyle::SystemThickMaterial, mtm).into_super()
    };
    let view = UIVisualEffectView::initWithEffect(UIVisualEffectView::alloc(mtm), Some(&effect));
    round(&view, SIDE / 2.0);
    let inside = view.contentView();
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    inside.addSubview(content);
    activate(&[
        content.topAnchor().constraintEqualToAnchor(&view.topAnchor()),
        content.bottomAnchor().constraintEqualToAnchor(&view.bottomAnchor()),
        content.leadingAnchor().constraintEqualToAnchor(&view.leadingAnchor()),
        content.trailingAnchor().constraintEqualToAnchor(&view.trailingAnchor()),
    ]);
    view.into_super()
}

fn plain(mtm: MainThreadMarker, symbol: &str, said: &str, press: &Press, what: Pressed) -> Retained<UIButton> {
    let look = UIButtonConfiguration::plainButtonConfiguration(mtm);
    look.setImage(UIImage::systemImageNamed(&ns(symbol)).as_deref());
    let send = Rc::clone(press);
    let button =
        UIButton::buttonWithConfiguration_primaryAction(&look, Some(&action(mtm, "", None, move || send(what))));
    button.setAccessibilityLabel(Some(&ns(said)), mtm);
    activate(&[
        button.heightAnchor().constraintEqualToConstant(SIDE),
        button.widthAnchor().constraintEqualToConstant(SIDE),
    ]);
    button
}
