//! What the user chose to check and format each language with, as the settings of a window's folder say (E546).

use std::path::Path;

use ide_core::settings::Settings;
use ide_lsp::Choices;

pub(crate) fn choices(folder: &Path) -> Choices {
    ide_lsp::keys::choices(&Settings::load_user().in_project(folder))
}
