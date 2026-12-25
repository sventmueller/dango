//! What the user chose to check and format each language with, as the settings of a window's folder say (E546).

use std::path::Path;

use ide_core::settings::Settings;
use ide_lsp::Choices;

use crate::keys::{CHECKER, EMMET, FORMATTER};

/// The choices for the files of the window folder `folder`.
pub(crate) fn choices(folder: &Path) -> Choices {
    let settings = Settings::load_user().in_project(folder);
    Choices {
        emmet: settings.get(&EMMET),
        checkers: settings.get(&CHECKER),
        formatters: settings.get(&FORMATTER),
    }
}
