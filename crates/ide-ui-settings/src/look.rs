//! The page of the look: the shared settings of theme, file icons and transparency among this window's rows, and what
//! they ask of the app's settings.

use ide_core::settings::Settings;
use ide_ui_common::appearance::Wish;
use std::rc::Rc;

use ide_ui_extensions::{LookSettings, Section};
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSTextField, NSView};

use crate::form::{self, Row};
use crate::keys::{APPEARANCE, Appearance, THEME, TRANSPARENCY};

pub(crate) struct LookPage {
    controls: Retained<LookSettings>,
    sections: Vec<Section>,
}

impl LookPage {
    pub(crate) fn new(state: &Rc<ide_ui_extensions::State>, mtm: MainThreadMarker) -> LookPage {
        let (controls, sections) = LookSettings::new(state, mtm, form::show);
        LookPage { controls, sections }
    }

    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = MainThreadMarker::from(&*self.controls);
        let mut views = Vec::new();
        for section in &self.sections {
            views.push(form::heading(mtm, section.title));
            let rows: Vec<Row> = section.rows.iter().map(|row| laid_out(mtm, row)).collect();
            views.push(form::grid(mtm, &rows));
        }
        let page = form::page(mtm, &form::stack(mtm, &views));
        self.controls.reload();
        page
    }

    pub(crate) fn reload(&self) {
        self.controls.reload();
    }
}

fn laid_out(mtm: MainThreadMarker, row: &ide_ui_extensions::Row) -> Row {
    if row.title.is_empty() {
        if let Some(note) = row.control.downcast_ref::<NSTextField>() {
            note.setPreferredMaxLayoutWidth(form::TEXT);
        }
        return Row::under(&row.control);
    }
    let made = Row::group(mtm, row.title, &row.control, &row.baseline);
    match row.detail {
        Some(detail) => made.detail(mtm, detail),
        None => made,
    }
}

/// How the windows should look, as `settings` hold it.
pub fn wish(settings: &Settings) -> Wish {
    Wish {
        dark: settings.get(&APPEARANCE).dark(),
        choice: settings.get(&THEME),
        transparency: settings.get(&TRANSPARENCY),
    }
}

/// Stores what of `wish` differs from the user's settings; whether it was kept.
pub fn store_wish(wish: &Wish) -> bool {
    let mut settings = Settings::load_user();
    let before = self::wish(&settings);
    let appearance = match wish.dark {
        None => Appearance::System,
        Some(false) => Appearance::Light,
        Some(true) => Appearance::Dark,
    };
    let written = [
        (before.dark != wish.dark).then(|| settings.set(&APPEARANCE, &appearance)),
        (before.choice != wish.choice).then(|| settings.set(&THEME, &wish.choice)),
        (before.transparency != wish.transparency).then(|| settings.set(&TRANSPARENCY, &wish.transparency)),
    ];
    let written = written.into_iter().flatten().collect::<std::io::Result<()>>();
    ide_ui_common::unsaved::kept("settings", written)
}
