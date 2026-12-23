//! The face, size and colours a terminal view draws with: the fonts at its window's scale, which the render thread
//! takes up too, and the theme the settings name for the system's appearance.

use std::cell::{Cell, Ref, RefCell};
use std::rc::Rc;

use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::palette::{self, Theme};
use ide_ui_terminal_render::render::Fonts;
use ide_ui_terminal_render::shape::Typography;
use ide_ui_terminal_render::thread::Face;
use objc2::DefinedClass;
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
};
use objc2_foundation::{NSArray, NSString};

use crate::view::TerminalView;

/// What a terminal view draws its text with.
pub(crate) struct Appearance {
    size: Cell<f64>,
    fonts: RefCell<Option<Rc<Fonts>>>,
    theme: RefCell<Theme>,
}

impl Appearance {
    /// Fonts of `size` points, in the light theme until the view learns its appearance.
    pub(crate) fn new(size: f64) -> Appearance {
        Appearance {
            size: Cell::new(size),
            fonts: RefCell::new(None),
            theme: RefCell::new(palette::theme(false, false)),
        }
    }

    pub(crate) fn size(&self) -> f64 {
        self.size.get()
    }

    /// Draws with fonts of `size` points from now on; whether that changed the size.
    pub(crate) fn set_size(&self, size: f64) -> bool {
        if (self.size.replace(size) - size).abs() < f64::EPSILON {
            return false;
        }
        self.fonts.borrow_mut().take();
        true
    }

    /// Takes up the settings' face and size again.
    pub(crate) fn reload(&self) {
        self.fonts.borrow_mut().take();
        self.size.set(crate::host::settings_host().config().face().size);
    }

    pub(crate) fn theme(&self) -> Ref<'_, Theme> {
        self.theme.borrow()
    }

    pub(crate) fn fonts(&self, view: &TerminalView) -> Rc<Fonts> {
        let scale = view.window().map_or(2.0, |window| window.backingScaleFactor());
        let mut fonts = self.fonts.borrow_mut();
        match fonts.as_ref() {
            Some(current) if (current.metrics.scale - scale).abs() < f64::EPSILON => current.clone(),
            _ => {
                let face = self.face();
                let made = Rc::new(Fonts::styled(&face.family, face.size, scale, &face.typography));
                view.ivars().metal.with_renderer(|renderer| renderer.set_face(face));
                *fonts = Some(made.clone());
                made
            }
        }
    }

    pub(crate) fn face(&self) -> Face {
        let font = crate::host::settings_host().config().face();
        Face {
            typography: Typography::of(&font),
            family: font.family,
            size: self.size.get(),
        }
    }

    pub(crate) fn update_theme(&self, view: &TerminalView) {
        let names = NSArray::from_slice(&[
            constant!(NSAppearanceNameAqua),
            constant!(NSAppearanceNameDarkAqua),
            constant!(NSAppearanceNameAccessibilityHighContrastAqua),
            constant!(NSAppearanceNameAccessibilityHighContrastDarkAqua),
        ]);
        let best = view.effectiveAppearance().bestMatchFromAppearancesWithNames(&names);
        let is = |name: &NSString| best.as_deref() == Some(name);
        let dark =
            is(constant!(NSAppearanceNameDarkAqua)) || is(constant!(NSAppearanceNameAccessibilityHighContrastDarkAqua));
        let high_contrast = is(constant!(NSAppearanceNameAccessibilityHighContrastAqua))
            || is(constant!(NSAppearanceNameAccessibilityHighContrastDarkAqua));
        let config = crate::host::settings_host().config();
        let name = if dark { &config.theme.dark } else { &config.theme.light };
        let chosen = crate::host::settings_host().themes().get(name, dark, high_contrast);
        let theme = Theme::from_config(&chosen, config.theme.minimum_contrast);
        if *self.theme.borrow() == theme {
            return;
        }
        view.with_session(|session| session.set_palette(theme.palette.clone()));
        view.ivars().metal.with_renderer(|renderer| {
            renderer.set_theme(theme.clone());
        });
        *self.theme.borrow_mut() = theme;
        view.ivars().field.style(view);
        view.ivars().screen.refresh(view, true);
    }
}
