//! Which one tool formats an editor's document (E546): the language's server, Prettier, or Oxfmt or Ruff through their
//! own server beside it.

use std::path::Path;

use ide_lsp::Language;
use ide_project::prettier::{self, Formatter};

use crate::chosen::choices;
use crate::editor::{Editor, state_of};
use crate::host;
use crate::languages::language_in;

/// Who formats `view`.
pub(crate) fn of(view: &dyn Editor) -> Formatter {
    let Some(file) = view.document().path().map(Path::to_path_buf) else {
        return Formatter::Server;
    };
    let Some(root) = view.project_root() else {
        return Formatter::Server;
    };
    let language = language_in(&state_of(view), view).map(|(language, _)| language);
    of_file(&file, &root, language.as_ref())
}

/// Who formats `file` of the window folder `root`, whose server is that of `language` if it has one. On a remote
/// workspace's copy the tools beside the language's server do not run, but for Prettier, which runs on the server where
/// the project or the user asks for it.
pub(crate) fn of_file(file: &Path, root: &Path, language: Option<&Language>) -> Formatter {
    let copy = host::copy_of(root).is_some();
    if !copy && !host::is_trusted(root) {
        return Formatter::Server;
    }
    let choices = choices(root);
    let formatter = choices.formatter(file, root, language);
    if !copy {
        return formatter;
    }
    let asked = || prettier::has_config(file, root) || choices.chose_formatter(file, language);
    if formatter == Formatter::Prettier && host::prettier_there(root).is_some() && asked() {
        Formatter::Prettier
    } else {
        Formatter::Server
    }
}

/// The server beside the language's own that `formatter` is.
pub(crate) fn companion(formatter: Formatter) -> Option<Language> {
    match formatter {
        Formatter::Oxfmt => Some(Language::Oxfmt),
        Formatter::Ruff => Some(Language::Ruff),
        Formatter::Server | Formatter::Prettier => None,
    }
}
