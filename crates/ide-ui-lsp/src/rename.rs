//! Renaming a symbol across the files of the folder, and formatting a document, on request or when it is saved.

use crate::EditorSerial;
use crate::held::commands::Asked;
use std::time::Duration;

use crate::keys;
use ide_core::settings::Settings;
use ide_lsp::lsp_types::{FormattingOptions, PrepareRenameResponse};
use ide_lsp::{Error, offsets as text};
use ide_project::prettier::Formatter;
use ide_ui_common::alert::{Alert, Role, first, warn};
use objc2::MainThreadOnly;
use objc2_app_kit::NSTextField;
use objc2_foundation::{NSPoint, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::editor::{Editor, state_of};
use crate::formatting::{By, Owed, Prepared, Then, settle, waiting};
use crate::host as editor;
use crate::servers::{next_id, server_by_id, server_offering, slot};
use crate::{LspState, edits, formatter, prettier};
use ide_ui_common::scale;
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{main_after, main_soon, ns};

/// How long saving waits for the server's formatting before it saves the text as it is.
const FORMAT_WAIT: Duration = Duration::from_secs(2);

/// The word of letters, digits and underscores around UTF-16 offset `index` of `text`.
fn word_at(text: &str, index: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let is_word = |u: &u16| char::from_u32(u32::from(*u)).is_some_and(|c| c.is_alphanumeric() || c == '_');
    let start = units[..index.min(units.len())]
        .iter()
        .rposition(|u| !is_word(u))
        .map_or(0, |p| p + 1);
    let end = units[index.min(units.len())..]
        .iter()
        .position(|u| !is_word(u))
        .map_or(units.len(), |p| index + p);
    String::from_utf16_lossy(&units[start..end.max(start)])
}

fn renaming(view: &dyn Editor) -> Option<(ide_lsp::Server, ide_lsp::lsp_types::Uri)> {
    server_offering(&state_of(view), view, "renameProvider", "textDocument/rename")
}

fn formatting(state: &LspState, view: &dyn Editor) -> Option<(ide_lsp::Server, ide_lsp::lsp_types::Uri)> {
    server_offering(state, view, "documentFormattingProvider", "textDocument/formatting")
}

/// Asks for a new name for the symbol at the cursor, after the server said it can be renamed.
pub fn rename(view: &dyn Editor) {
    let Some((server, uri)) = renaming(view) else {
        return;
    };
    let index = view.selectedRange().location;
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    let started = server.prepare_rename(&uri, position, move |answer| {
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            if view.document().revision() != revision {
                return changed_meanwhile(&*view);
            }
            let current = match answer {
                Ok(Some(PrepareRenameResponse::RangeWithPlaceholder { placeholder, .. })) => placeholder,
                Ok(Some(PrepareRenameResponse::Range(range))) => {
                    let range = text::range(view.document().text(), range);
                    let range = objc2_foundation::NSRange::new(range.start, range.end - range.start);
                    view.string().substringWithRange(range).to_string()
                }
                Ok(Some(PrepareRenameResponse::DefaultBehavior { .. })) => word_at(&view.string().to_string(), index),
                Ok(None) | Err(_) => {
                    objc2_app_kit::NSBeep();
                    return;
                }
            };
            ask_name(&*view, index, &current);
        });
    });
    if let Err(Error::Unsupported(_)) = started {
        let current = word_at(&view.string().to_string(), index);
        ask_name(view, index, &current);
    }
}

fn ask_name(view: &dyn Editor, index: usize, current: &str) {
    let Some(window) = view.window() else { return };
    let mtm = view.mtm();
    let field = NSTextField::textFieldWithString(&ns(current), mtm);
    scale::follow(&field);
    field.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(scaled(280.0), scaled(24.0)),
    ));
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    Alert::new(mtm, &tf("„{}“ umbenennen", &[current]))
        .informative(t("Der neue Name gilt in allen Dateien des Ordners."))
        .button(t("Umbenennen"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .sheet(&window, move |response| {
            let name = field.stringValue().to_string();
            if first(response)
                && !name.trim().is_empty()
                && let Some(view) = editor::find_editor(serial)
            {
                if view.document().revision() == revision {
                    rename_to(&*view, index, name.trim());
                } else {
                    changed_meanwhile(&*view);
                }
            }
        });
}

/// Says that the text changed since the renaming began, so that another symbol may stand where it was asked for.
fn changed_meanwhile(view: &dyn Editor) {
    warn(
        view.mtm(),
        t("Umbenennen fehlgeschlagen"),
        t("Die Datei hat sich inzwischen geändert"),
    );
}

/// Renames the symbol at UTF-16 offset `index` to `name` in every file the server names.
#[cfg_attr(
    not(feature = "selftest"),
    expect(unreachable_pub, reason = "the self-test re-exports it")
)]
pub fn rename_to(view: &dyn Editor, index: usize, name: &str) {
    let Some((server, uri)) = renaming(view) else {
        return;
    };
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let asked = Asked::now();
    let _ = server.rename(&uri, position, name, move |answer| {
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            let Some(folder) = view.project_root() else {
                return;
            };
            let problem = match answer {
                Ok(Some(edit)) => {
                    return edits::apply_kept(&state_of(&*view), &folder, &edit, true, Some(asked), |applied, _| {
                        if let (Err(failure), Some(mtm)) = (applied, objc2::MainThreadMarker::new()) {
                            warn(mtm, t("Umbenennen fehlgeschlagen"), &failure.message);
                        }
                    });
                }
                Ok(None) => t("Der Sprachserver nennt nichts umzubenennen.").to_string(),
                Err(error) => error.to_string(),
            };
            warn(view.mtm(), t("Umbenennen fehlgeschlagen"), &problem);
        });
    });
}

fn options(view: &dyn Editor) -> FormattingOptions {
    view.formatting_options()
}

/// Formats the document with the one tool that formats it, as one undoable step; `then`, such as saving, runs
/// afterwards, also when nothing changed, the tool is not there or its server did not answer within `FORMAT_WAIT`.
pub fn format(view: &dyn Editor, then: Option<Then>) {
    let state = state_of(view);
    let formatter = formatter::of(view);
    let (server, then) = match formatter::companion(formatter) {
        Some(language) => match companion_of(&state, view, &language) {
            Some(server) => (Some(server), then),
            None => return not_ready(view, language.name(), then),
        },
        None if formatter == Formatter::Prettier => match prettier::format(&state, view, then) {
            Ok(()) => return,
            Err(then) => return not_ready(view, "Prettier", then),
        },
        None => (formatting(&state, view), then),
    };
    let Some((server, uri)) = server else {
        if let Some(then) = then {
            then(view);
        }
        return;
    };
    let serial = view.lsp().borrow().serial;
    let id = next_id(&state);
    let revision = view.document().revision();
    let snapshot = view.document().text().clone();
    let asked = then.is_none();
    let waits = state.formatting.start(serial, id, revision, then.map(waiting));
    let owed = Owed::new(serial, id, By::Server, revision);
    let started = server.format(&uri, options(view), move |answer| {
        owed.plan_server_edits(snapshot, answer);
    });
    match started {
        Ok(_) if waits => main_after(FORMAT_WAIT, move || settle(serial, id, By::Server, Prepared::Nothing)),
        Ok(_) => {}
        Err(error) => {
            if asked {
                warn(view.mtm(), t("Formatieren fehlgeschlagen"), &error.to_string());
            }
            settle(serial, id, By::Server, Prepared::Nothing);
        }
    }
}

/// Says that `tool`, which formats `view`, is missing or does not run yet, and goes on with `then`: no other tool formats
/// in its place, as that would put the project into another style.
fn not_ready(view: &dyn Editor, tool: &str, then: Option<Then>) {
    crate::status::note(view, &tf("Ohne Formatieren: {} ist noch nicht bereit", &[tool]));
    if let Some(then) = then {
        then(view);
    }
}

/// Saves `view` as ⌘S does, with `write`, such as `Editor::save_soon`: fixed and formatted first when the settings ask
/// for it and the servers can.
pub fn save(view: &dyn Editor, write: Then) {
    let wanted = view
        .project_root()
        .is_some_and(|root| Settings::load_user().in_project(&root).get(&keys::FORMAT_ON_SAVE));
    let state = state_of(view);
    let can = |view: &dyn Editor| {
        formatter::of(view) != Formatter::Server
            || formatting(&state_of(view), view).is_some_and(|(server, _)| {
                server
                    .capabilities()
                    .is_some_and(|c| c.document_formatting_provider.is_some())
            })
    };
    let format_then_save = move |view: &dyn Editor| {
        if wanted && can(view) {
            format(view, Some(write));
        } else {
            write(view);
        }
    };
    let fixes = ide_core::settings::Settings::load_user().get(&keys::ESLINT_FIX_ON_SAVE);
    match companion_of(&state, view, &ide_lsp::Language::Eslint).filter(|_| fixes) {
        Some((server, uri)) => fix_all(&state, view, &server, &uri, Box::new(format_then_save)),
        None => format_then_save(view),
    }
}

/// The running server of `language` beside the main one of `view`, if one serves its file.
fn companion_of(
    state: &LspState,
    view: &dyn Editor,
    language: &ide_lsp::Language,
) -> Option<(ide_lsp::Server, ide_lsp::lsp_types::Uri)> {
    let root = view.project_root()?;
    let ids: Vec<u64> = view.lsp().borrow().companions.iter().map(|(id, _)| *id).collect();
    ids.into_iter()
        .find(|id| slot(state, &root, *id).is_some_and(|slot| slot.language == *language))
        .and_then(|id| server_by_id(state, view, id))
}

/// Whether a formatter with a server of its own runs beside the main server of `view`.
pub(crate) fn companion_formats(state: &LspState, view: &dyn Editor) -> bool {
    [ide_lsp::Language::Oxfmt, ide_lsp::Language::Ruff]
        .iter()
        .any(|language| companion_of(state, view, language).is_some())
}

/// Runs ESLint's `source.fixAll.eslint` on the whole document, applied only to the revision it was asked for, then
/// `then`; also when it fails or takes longer than `FORMAT_WAIT`.
fn fix_all(state: &LspState, view: &dyn Editor, server: &ide_lsp::Server, uri: &ide_lsp::lsp_types::Uri, then: Then) {
    use ide_lsp::lsp_types::{CodeActionKind, Position, Range};
    let serial = view.lsp().borrow().serial;
    let revision = view.document().revision();
    let id = next_id(state);
    let lines = u32::try_from(view.document().text().line_count()).unwrap_or(u32::MAX);
    let whole = Range::new(Position::new(0, 0), Position::new(lines, 0));
    state.formatting.start(serial, id, revision, Some(waiting(then)));
    let only = Some(vec![CodeActionKind::new("source.fixAll.eslint")]);
    let started = server.code_actions(uri, whole, Vec::new(), only, move |answer| {
        main_soon(move || fixed(serial, id, answer));
    });
    if started.is_err() {
        settle(serial, id, By::Server, Prepared::Nothing);
        return;
    }
    main_after(FORMAT_WAIT, move || settle(serial, id, By::Server, Prepared::Nothing));
}

/// ESLint answered the fixes of job `id` of the editor `serial`: they apply to the revision they were asked for, and
/// what waits for them runs once they did.
fn fixed(serial: EditorSerial, id: u64, answer: Result<Vec<ide_lsp::lsp_types::CodeActionOrCommand>, Error>) {
    use ide_lsp::lsp_types::CodeActionOrCommand;
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    let state = state_of(&*view);
    let Some(ended) = state.formatting.finish(serial, id) else {
        return;
    };
    let edit = answer.ok().and_then(|actions| {
        actions.into_iter().find_map(|action| match action {
            CodeActionOrCommand::CodeAction(action) => action.edit,
            CodeActionOrCommand::Command(_) => None,
        })
    });
    match (edit, view.project_root()) {
        (Some(edit), Some(folder)) if view.document().revision() == ended.revision => {
            // What waits stays here on the main thread until the edit is applied.
            state.formatting.start(serial, id, ended.revision, ended.then);
            edits::apply_kept(&state, &folder, &edit, true, Some(Asked::now()), move |_, _| {
                main_soon(move || settle(serial, id, By::Server, Prepared::Nothing));
            });
        }
        _ => {
            if let Some(then) = ended.then {
                then(serial);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::word_at;

    #[test]
    fn the_word_at_the_cursor_is_what_renaming_offers_to_change() {
        let text = "let total_2 = önce(x);";
        assert_eq!(word_at(text, 6), "total_2");
        assert_eq!(word_at(text, 4), "total_2", "at the word's start");
        assert_eq!(word_at(text, 11), "total_2", "right after its end");
        assert_eq!(word_at(text, 15), "önce");
        assert_eq!(word_at(text, 12), "");
        assert_eq!(word_at("😀name", 2), "name", "an emoji is no part of a word");
        assert_eq!(word_at("abc", 99), "abc");
    }
}
