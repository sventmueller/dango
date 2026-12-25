//! Snippets as a source of the completion list beside the servers (E544): the user's own and those of installed
//! packages, which need neither a server nor the network nor the user's trust in the folder.

use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use ide_core::lane::{DISK, READS};
use ide_lsp::lsp_types::{CompletionItem, CompletionItemKind};
use ide_snippets::matching::{Match, Rank, matches};
use ide_snippets::syntax::Snippet;
use ide_snippets::{Context, Language, Problem, Sources, Template, Why};
use ide_ui_common::disk::asked;
use ide_ui_common::text_view::EditorSerial;
use ide_ui_common::workspace_host::{Files, Workspace};
use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
use splat_i18n::{t, tf};

use crate::editor::{Editor, state_of};
use crate::held::completion::{Answer, Origin};
use crate::host;
use crate::languages::{custom_servers, first_line};
use crate::state::State;

/// How much of a line before the cursor a prefix is compared with, in characters.
const BEFORE: usize = 200;

/// Offers the snippets of the folders and files `installed`, those of installed packages, from the next completion on.
pub fn use_installed_snippets(state: &State, installed: Vec<PathBuf>) {
    *state.snippets.installed.borrow_mut() = installed;
}

/// The folder of the user's own snippet files.
fn own_folder() -> PathBuf {
    ide_core::paths::data_dir().join("snippets")
}

/// The language whose snippets `view` is offered.
fn language(view: &dyn Editor) -> Language {
    let document = view.document();
    let path = document.path();
    let state = state_of(view);
    let packaged = || {
        let catalog = state.packaged.catalog.borrow();
        let entry = catalog.language_of(path?, first_line(view).as_deref())?;
        Some(entry.lower_name())
    };
    let built_in = path.and_then(|path| state.packaged.catalog.borrow().built_in(path, &custom_servers()));
    let served = built_in.map(|(_, id)| id).or_else(packaged);
    let known = served.as_deref().or_else(|| document.language().map(|l| l.name()));
    Language::of_file(path, known)
}

/// Hands `then` the snippets for `view` as the files are now, on the main thread: before this returns if the disk
/// answers in time, else once it does. Whether it was asked; `then` never runs otherwise.
pub(crate) fn ask(state: &State, view: &dyn Editor, then: impl FnOnce(Vec<Arc<Template>>) + Send + 'static) -> bool {
    let (serial, language) = (view.serial(), language(view));
    let library = state.snippets.library.clone();
    let sources = Sources {
        own: own_folder(),
        installed: state.snippets.installed.borrow().clone(),
    };
    asked(
        &READS,
        "reading the snippets",
        move || library.find(&sources, &language),
        move |found| {
            for problem in &found.problems {
                tell(serial, problem);
            }
            then(found.templates);
        },
    )
}

/// Says in the status bar what is wrong with a file of the user's own; the log hears of any other problem.
fn tell(serial: EditorSerial, problem: &Problem) {
    if problem.own
        && let Why::Syntax(error) = &problem.why
        && let Some(view) = host::find_editor(serial)
    {
        let name = problem.path.file_name().unwrap_or_default().to_string_lossy();
        crate::status::note(&*view, &tf("{} ist ungültig: {}", &[&name, &error.to_string()]));
    } else {
        ide_core::diag::report("snippets", format!("{}: {}", problem.path.display(), problem.why));
    }
}

/// The rows of `templates` in the completion list.
pub(crate) fn answer(templates: &[Arc<Template>]) -> Answer {
    let (items, origins) = templates
        .iter()
        .flat_map(|template| items(template).map(|item| (item, Origin::Snippet(template.clone()))))
        .unzip();
    Answer {
        items,
        origins,
        incomplete: false,
    }
}

/// The rows of `template` in the completion list, one for each of its prefixes.
fn items(template: &Template) -> impl Iterator<Item = CompletionItem> {
    template.prefixes.iter().map(|prefix| CompletionItem {
        label: prefix.clone(),
        kind: Some(CompletionItemKind::SNIPPET),
        detail: Some(template.description.as_ref().unwrap_or(&template.name).clone()),
        ..CompletionItem::default()
    })
}

/// The text before the cursor of `view` in its line, or the last part of a long one; empty while something is
/// selected, which a snippet replaces instead of what was typed.
pub(crate) fn before(view: &dyn Editor) -> String {
    let selection = view.selectedRange();
    if selection.length > 0 {
        return String::new();
    }
    let document = view.document();
    let text = document.text();
    let Ok(cursor) = text.utf16_to_byte(selection.location) else {
        return String::new();
    };
    let Some(line) = text.line_content(text.line_of(cursor)) else {
        return String::new();
    };
    let rope = text.rope();
    let end = rope.byte_to_char(cursor);
    let start = rope
        .byte_to_char(line.start.min(cursor))
        .max(end.saturating_sub(BEFORE));
    rope.slice(start..end).to_string()
}

/// Where the snippet row `prefix` stands in the list after `before` was typed, against `SERVER_START` and
/// `SERVER_LETTERS` of a server's row; `None` if it does not fit.
pub(crate) fn place(before: &str, prefix: &str) -> Option<u8> {
    matches(before, prefix).map(|found| match found.rank {
        Rank::Exact => 0,
        Rank::Start => 3,
        Rank::Letters => 4,
    })
}

/// The place of a server's row that starts with what was typed.
pub(crate) const SERVER_START: u8 = 1;
/// The place of a server's row that has the letters typed in order.
pub(crate) const SERVER_LETTERS: u8 = 2;

/// Whether `typed`, no part of a word and now the end of `before`, goes on typing `prefix`, as the hyphen of
/// `for-each` does.
pub(crate) fn goes_on(before: &str, typed: &str, prefix: &str) -> bool {
    matches(before, prefix).is_some_and(|m| m.rank != Rank::Letters && m.typed > typed.encode_utf16().count())
}

/// What the row `prefix` of `template` inserts in `view`, `selected` being the text selected when the list was asked
/// for, and the UTF-16 range it takes the place of.
pub(crate) fn insertion(
    view: &dyn Editor,
    template: &Template,
    prefix: &str,
    selected: &str,
) -> (Range<usize>, Snippet) {
    let selection = view.selectedRange();
    let before = before(view);
    let typed = matches(&before, prefix).map_or(0, |Match { typed, .. }| typed);
    let start = selection.location.saturating_sub(typed);
    let (language, folder) = (language(view), view.project_root());
    let options = view.formatting_options();
    let unit = if options.insert_spaces {
        " ".repeat(usize::try_from(options.tab_size).unwrap_or(4))
    } else {
        "\t".to_string()
    };
    let document = view.document();
    let text = document.text();
    let cursor = text.utf16_to_byte(selection.location).unwrap_or_default();
    let line_index = text.line_of(cursor);
    let line = text.line(line_index).unwrap_or_default();
    let line = line.trim_end_matches(['\n', '\r']);
    let context = Context {
        file: document.path(),
        folder: folder.as_deref(),
        selected,
        line,
        line_index,
        word: last_word(&before),
        clipboard: &clipboard,
        indent: indentation(line, &before, typed),
        unit: &unit,
        ..Context::new(&language)
    };
    (start..selection.location + selection.length, template.expand(&context))
}

/// The spaces and tabs `line` begins with, up to where the snippet goes after `before` without its last `typed` units.
fn indentation<'a>(line: &'a str, before: &str, typed: usize) -> &'a str {
    let indent = &line[..line.len() - line.trim_start_matches([' ', '\t']).len()];
    let blank = before.chars().all(|c| c == ' ' || c == '\t');
    // Typed white space is no indentation, and neither is what follows a cursor within it.
    if blank && !before.is_empty() && typed == 0 {
        &indent[..indent.len().min(before.len())]
    } else {
        indent
    }
}

fn last_word(before: &str) -> &str {
    let start = before.trim_end_matches(|c: char| c.is_alphanumeric() || c == '_').len();
    &before[start..]
}

fn clipboard() -> String {
    NSPasteboard::generalPasteboard()
        .stringForType(ide_ui_common::constant!(NSPasteboardTypeString))
        .map(|text| text.to_string())
        .unwrap_or_default()
}

/// Opens the user's snippets for the language of `view` in its window, in a new file with an example if there is none.
pub fn edit_snippets(view: &dyn Editor) {
    let Some(window) = view.workspace_id() else { return };
    let language = language(view);
    let explained = [
        t("Eigene Snippets für diese Sprache: „prefix“ ist das Kürzel, „body“ der Text mit einem Eintrag je Zeile."),
        t("Tab springt von $1 zu $2 und zuletzt zu $0, ${1:name} gibt einen Text vor."),
    ];
    asked(
        &DISK,
        "opening the user's snippets",
        move || ide_snippets::own::file(&own_folder(), &language, &explained),
        move |file| match file {
            Ok(path) => Workspace::new(window).open_file(&path),
            Err(error) => {
                if let Some(mtm) = ide_core::main_thread::marker() {
                    let message = t("Die Snippets ließen sich nicht öffnen");
                    ide_ui_common::alert::warn(mtm, message, &error.to_string());
                }
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_prefix_typed_exactly_comes_first_and_every_other_snippet_below_the_servers() {
        assert_eq!(place("for", "for"), Some(0));
        assert!(place("fo", "for") > Some(SERVER_LETTERS));
        assert!(place("fr", "for") > place("fo", "for"));
        assert!(place("", "for") > Some(SERVER_LETTERS));
        assert_eq!(place("x", "for"), None);
    }

    #[test]
    fn a_character_within_a_prefix_goes_on_typing_it_and_any_other_does_not() {
        assert!(goes_on("  for-", "-", "for-each"));
        assert!(!goes_on("  for.", ".", "for-each"));
        assert!(!goes_on("a<", "<", "<div"), "it only begins one");
        assert!(!goes_on("fr-", "-", "for-each"));
    }

    #[test]
    fn a_snippet_has_a_row_per_prefix_that_says_what_it_is() {
        let template = Template {
            name: "Loop".into(),
            prefixes: vec!["for".into(), "each".into()],
            ..Template::default()
        };
        let rows: Vec<(String, Option<String>)> = items(&template).map(|i| (i.label, i.detail)).collect();
        assert_eq!(
            rows,
            [
                ("for".into(), Some("Loop".into())),
                ("each".into(), Some("Loop".into()))
            ]
        );
    }

    #[test]
    fn further_lines_are_indented_like_the_line_up_to_the_cursor() {
        assert_eq!(indentation("    for", "    for", 3), "    ");
        assert_eq!(indentation("\t  x", "\t  x", 0), "\t  ");
        assert_eq!(indentation("        ", "    ", 0), "    ");
        assert_eq!(indentation("    x", "", 0), "    ", "a selection");
        assert_eq!(indentation("", "", 0), "");
    }

    #[test]
    fn the_word_before_the_cursor_ends_the_text() {
        assert_eq!(last_word("let größe_2"), "größe_2");
        assert_eq!(last_word("x."), "");
    }
}
