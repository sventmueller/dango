//! The face, size and colours a terminal view draws with: the fonts at its window's scale, which the render thread
//! takes up too, and the theme the settings name for the system's appearance.

use std::rc::Rc;

use ide_ui_common::ground;
use ide_ui_terminal_render::constant;
use ide_ui_terminal_render::palette::Theme;
use ide_ui_terminal_render::render::{self, Fonts};
use ide_ui_terminal_render::shape::Typography;
use ide_ui_terminal_render::thread::Face;
use objc2::DefinedClass;
use objc2_app_kit::{
    NSAppearanceCustomization, NSAppearanceNameAccessibilityHighContrastAqua,
    NSAppearanceNameAccessibilityHighContrastDarkAqua, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
};
use objc2_foundation::{NSArray, NSString};

use crate::held::appearance::Appearance;
use crate::view::TerminalView;

impl Appearance {
    /// Takes up the settings' face and size again.
    pub(crate) fn reload(&self) {
        self.fonts.borrow_mut().take();
        self.size.set(crate::host::settings_host().config().face().size);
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
        let own = config.own_theme();
        let choice = own.unwrap_or(&config.theme);
        let name = if dark { &choice.dark } else { &choice.light };
        let mut chosen = crate::host::settings_host().themes().get(name, dark, high_contrast);
        // A profile's own colours stay under a theme of the app (E550).
        if own.is_none()
            && let Some(look) = ide_ui_common::theme::current()
        {
            crate::look::take(&mut chosen, &look, high_contrast);
        }
        let mut theme = Theme::from_config(&chosen, choice.minimum_contrast);
        let coated = ground::tint(view, &crate::held::field::colour::ns_colour(theme.palette.background));
        if coated && ground::behind_documents() {
            theme.ground = 0.0;
        }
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

impl TerminalView {
    /// The cell metrics, for turning positions into cells.
    pub(crate) fn metrics(&self) -> render::Metrics {
        self.ivars().appearance.fonts(self).metrics
    }
}
