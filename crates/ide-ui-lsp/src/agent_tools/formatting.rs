//! Formatting a file for an agent with the formatter the user's settings pick for it, as the editor does (E546): the
//! tool's text becomes the fewest edits, which go the way of every change of an agent.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_agent_core::language::{Cancellation, Changed, LanguageError, Reply};
use ide_document::spacing::{self, Indent};
use ide_document::{Document, Reformat, Text};
use ide_lsp::lsp_types::{FormattingOptions, TextEdit, Uri, WorkspaceEdit};
use ide_lsp::{Server, offsets, uri};
use ide_project::editorconfig::{self, IndentStyle};
use ide_project::prettier::{Formatter, Outcome};
use ide_ui_common::util::spawn_with;

use super::change::{Change, Held};
use super::{Inner, Open, ask_first, failed, hold, ready};
use crate::editor::Editor;
use crate::held::agent_actions::Found;
use crate::held::commands::Asked;
use crate::languages::language_of;
use crate::{LspState, formatter, host, prettier};

/// The columns of a level where neither `.editorconfig` nor the lines say, as in the editor.
const WIDTH: usize = 4;

/// The file an agent wants formatted.
struct Job {
    inner: Arc<Inner>,
    /// The window's folder it is in.
    folder: PathBuf,
    /// Its path as the window names it, and its real one.
    shown: PathBuf,
    real: PathBuf,
    cancel: Cancellation,
}

/// Formats the file `real`, by its real path.
pub(super) fn file(inner: &Arc<Inner>, state: &LspState, real: PathBuf, cancel: &Cancellation, reply: Reply<Changed>) {
    let shown = inner.paths.to_window(&real);
    let Some(folder) = ready::folder_of(state, &inner.paths.root, &shown) else {
        reply(Err(LanguageError::NoServer));
        return;
    };
    let job = Job {
        inner: inner.clone(),
        folder,
        shown,
        real,
        cancel: cancel.clone(),
    };
    let way = state.way();
    let started = spawn_with("lsp-agent-format", reply, move |reply| {
        let text = ready::text_of(&job.real);
        let options = options_of(&job.real, text.as_deref().unwrap_or_default());
        way.soon(move |state| job.start(state, text, options, reply));
    });
    if let Err((reply, why)) = started {
        reply(Err(LanguageError::Failed(why.0)));
    }
}

/// How a server is asked to indent the file `path`, which holds `text`, where no editor shows it.
fn options_of(path: &Path, text: &str) -> FormattingOptions {
    let properties = editorconfig::for_file(path);
    let detected = spacing::detect_indent(text);
    let spaces = match properties.indent_style {
        Some(style) => style != IndentStyle::Tab,
        None => detected != Some(Indent::Tabs),
    };
    let width = match detected {
        _ if !spaces => properties.tab_columns(),
        Some(Indent::Spaces(found)) => properties.indent_columns().or(Some(found)),
        _ => properties.indent_columns(),
    };
    FormattingOptions {
        tab_size: u32::try_from(width.unwrap_or(WIDTH)).unwrap_or(4),
        insert_spaces: spaces,
        ..FormattingOptions::default()
    }
}

/// The editor that shows `shown`.
fn editor_of(shown: &Path) -> Option<Box<dyn Editor>> {
    let mut editors = host::all_editors().into_iter();
    editors.find(|view| view.document().path() == Some(shown))
}

impl Job {
    /// Asks the formatter of the file, which holds `disk` on disk; a server is asked with `options` unless an editor
    /// has its own.
    fn start(self, state: &LspState, disk: Option<String>, options: FormattingOptions, reply: Reply<Changed>) {
        if self.cancel.is_cancelled() {
            reply(Err(LanguageError::Cancelled));
            return;
        }
        let editor = editor_of(&self.shown);
        let options = editor.as_ref().map_or(options, |view| view.formatting_options());
        let served = language_of(state, &self.shown);
        let picked = formatter::of_file(&self.shown, &self.folder, served.as_ref().map(|(language, _)| language));
        if picked == Formatter::Prettier {
            let text = editor.map(|view| view.document().text().clone());
            return match text.or_else(|| disk.as_deref().map(Text::new)) {
                Some(text) => self.with_prettier(text, reply),
                None => reply(Err(unreadable())),
            };
        }
        let Some(companion) = formatter::companion(picked) else {
            let (inner, real, cancel) = (self.inner.clone(), self.real.clone(), self.cancel.clone());
            return inner.on_file(real, &cancel, reply, move |_, mut found, reply| {
                found.servers.truncate(1);
                self.ask(found, options, reply);
            });
        };
        let Some((_, language_id)) = served else {
            reply(Err(LanguageError::NoServer));
            return;
        };
        let wanted = vec![(companion.clone(), ide_lsp::root(&companion, &self.shown, &self.folder))];
        let cancel = self.cancel.clone();
        ready::servers(state, self.folder.clone(), wanted, &cancel, move |state, ready| {
            let server = ready.map(|ready| ready.servers.into_iter().next().map(|(_, server)| server));
            match server {
                Ok(Some(server)) => ready::read(state, self.real.clone(), move |_, read| {
                    self.beside(server, &language_id, read, options, reply);
                }),
                Ok(None) | Err(LanguageError::NoServer) => reply(Err(LanguageError::Failed(format!(
                    "{}, which formats this file by the user's settings, is not installed or does not run",
                    companion.name()
                )))),
                Err(error) => reply(Err(error)),
            }
        });
    }

    /// Asks `server`, which formats beside the language's own, for the file with `read` on disk.
    fn beside(
        self,
        server: Server,
        language_id: &str,
        read: Option<String>,
        options: FormattingOptions,
        reply: Reply<Changed>,
    ) {
        let uri = uri::from_path(&self.shown);
        if let Some(text) = editor_of(&self.shown)
            .map(|view| view.document().text().to_string())
            .or(read)
        {
            hold(&server, &uri, language_id, &text);
        }
        let Some(text) = server.text(&uri) else {
            reply(Err(unreadable()));
            return;
        };
        let open = Open {
            servers: vec![server],
            folder: self.folder.clone(),
            uri,
            text,
            new: false,
        };
        let found = self.inner.whole(self.real.clone(), open);
        self.ask(found, options, reply);
    }

    /// Asks the one server of `found` to format its file.
    fn ask(self, found: Found, options: FormattingOptions, reply: Reply<Changed>) {
        let cancel = self.cancel.clone();
        let (servers, uri) = (found.servers.clone(), found.uri.clone());
        let Some(text) = servers.first().and_then(|server| server.text(&uri)) else {
            reply(Err(LanguageError::NoServer));
            return;
        };
        ask_first(
            found,
            &cancel,
            reply,
            |server, uri, _, done| server.format(uri, options.clone(), done),
            move |found, answer: Result<Vec<TextEdit>, _>, reply| match answer {
                Ok(edits) => {
                    let change = Change::of(found, found.asked.clone());
                    self.plan(change, Text::new(&text), move |text| of_server(text, edits), reply);
                }
                Err(error) => reply(Err(failed(&error))),
            },
        );
    }

    /// Runs Prettier on `text`, what the file's editor or else the disk holds.
    fn with_prettier(self, text: Text, reply: Reply<Changed>) {
        let Some(run) = prettier::run_of(self.shown.clone(), self.folder.clone()) else {
            let why = "Prettier, which formats this file by the user's settings, is not installed".into();
            reply(Err(LanguageError::Failed(why)));
            return;
        };
        let on_disk = editor_of(&self.shown).is_none();
        let change = Change {
            folder: self.folder.clone(),
            servers: Vec::new(),
            found: None,
            held: Vec::from_iter(on_disk.then(|| Held::Borrowed(self.shown.clone(), text.to_string()))),
            asked: Asked::now(),
        };
        let formatted = move |text: &Text| match prettier::outcome_of(&run, &text.to_string()) {
            Outcome::Formatted(formatted) => Ok(formatted),
            Outcome::Failed(why) => Err(LanguageError::Failed(format!("Prettier: {why}"))),
        };
        self.plan(change, text, formatted, reply);
    }

    /// Makes what `formatted` makes of `text`, off the main thread, a change that rests on `change`.
    fn plan(
        self,
        change: Change,
        text: Text,
        formatted: impl FnOnce(&Text) -> Result<String, LanguageError> + Send + 'static,
        reply: Reply<Changed>,
    ) {
        let way = self.inner.way.clone();
        let uri = uri::from_path(&self.shown);
        let started = spawn_with("lsp-agent-format", reply, move |reply| {
            let edit = formatted(&text).and_then(|new| edit_between(&uri, &text, &new));
            way.soon(move |_| match edit {
                _ if self.cancel.is_cancelled() => reply(Err(LanguageError::Cancelled)),
                Err(error) => reply(Err(error)),
                Ok(None) => reply(Ok(Changed::default())),
                // The edits name places of the text they were planned on.
                Ok(Some(_)) if editor_of(&self.shown).is_some_and(|view| *view.document().text() != text) => {
                    reply(Err(LanguageError::Stale(self.real)));
                }
                Ok(Some(edit)) => change.apply(&self.inner, &edit, &self.cancel, reply),
            });
        });
        if let Err((reply, why)) = started {
            reply(Err(LanguageError::Failed(why.0)));
        }
    }
}

fn unreadable() -> LanguageError {
    LanguageError::Failed("the file cannot be read as text or is too large".into())
}

/// The text a server's formatting `edits` make of `text`.
fn of_server(text: &Text, edits: Vec<TextEdit>) -> Result<String, LanguageError> {
    let ranges = edits
        .into_iter()
        .map(|edit| (offsets::range(text, edit.range), edit.new_text))
        .collect();
    crate::formatting::formatted(text, ranges)
        .ok_or_else(|| LanguageError::Failed("the server's edits lie outside the text".into()))
}

/// The edit of `uri` that turns `text` into `formatted`; `None` where they are the same.
fn edit_between(uri: &Uri, text: &Text, formatted: &str) -> Result<Option<WorkspaceEdit>, LanguageError> {
    let outside = || LanguageError::Failed("the formatted text could not be compared with the file".into());
    // The revision plays no part, as no document takes the plan itself.
    let plan = Reformat::plan(text, Document::untitled("").revision(), formatted);
    if plan.is_empty() {
        return Ok(None);
    }
    let edits = plan.utf16_edits(text).map_err(|_| outside())?;
    let edits: Option<Vec<TextEdit>> = edits
        .into_iter()
        .map(|(range, new)| {
            let range = ide_lsp::lsp_types::Range::new(
                offsets::position(text, range.start)?,
                offsets::position(text, range.end)?,
            );
            Some(TextEdit::new(range, new))
        })
        .collect();
    Ok(Some(WorkspaceEdit {
        changes: Some([(uri.clone(), edits.ok_or_else(outside)?)].into()),
        ..WorkspaceEdit::default()
    }))
}

#[cfg(test)]
mod tests {
    use ide_lsp::lsp_types::{Position, Range};

    use super::super::tests::{LIB, add_slot, inner, project, replies, starting_server};
    use super::*;
    use crate::held::servers::State;

    #[test]
    fn formatting_becomes_the_fewest_edits_and_none_for_a_formatted_file() {
        let uri = uri::from_path(Path::new("/w/a.rs"));
        let text = Text::new("let 😀=1;\nlet b = 2;\n");
        assert_eq!(edit_between(&uri, &text, "let 😀=1;\nlet b = 2;\n"), Ok(None));
        let edit = edit_between(&uri, &text, "let 😀 = 1;\nlet b = 2;\n").unwrap().unwrap();
        let edits = &edit.changes.unwrap()[&uri];
        assert!(
            edits.iter().all(|edit| edit.range.end.line == 0),
            "the line that is formatted stays: {edits:?}"
        );
    }

    #[test]
    fn a_servers_edits_make_the_whole_text_and_keep_its_last_break() {
        let text = Text::new("<p>\n</p>\n");
        let whole = Range::new(Position::new(0, 0), Position::new(2, 0));
        assert_eq!(
            of_server(&text, vec![TextEdit::new(whole, "<p></p>".into())]),
            Ok("<p></p>\n".into())
        );
    }

    #[test]
    fn a_file_without_an_editor_is_indented_as_its_editorconfig_or_its_lines_say() {
        let scratch = ide_core::testing::scratch("agent-format-options");
        std::fs::write(
            scratch.join(".editorconfig"),
            "root = true\n[*.go]\nindent_style = tab\ntab_width = 8\n",
        )
        .unwrap();
        let options = |name: &str, text: &str| {
            let options = options_of(&scratch.join(name), text);
            (options.tab_size, options.insert_spaces)
        };
        assert_eq!(options("a.go", "  x\n"), (8, false));
        assert_eq!(options("a.ts", "a\n  b\n    c\n  d\n"), (2, true));
        assert_eq!(options("a.ts", "a\n\tb\n\tc\n"), (4, false));
        assert_eq!(options("a.ts", ""), (4, true));
    }

    #[test]
    fn a_file_of_a_folder_nobody_trusts_is_not_formatted() {
        let (_scratch, root, _) = project("agent-format-untrusted", LIB);
        let outside = root.parent().unwrap().join("elsewhere");
        std::fs::create_dir_all(&outside).unwrap();
        let state = LspState::default();
        add_slot(
            &state,
            &outside,
            ide_lsp::Language::Rust,
            State::Running(starting_server()),
        );
        let (reply, heard) = replies();
        file(
            &inner(&outside, 1),
            &state,
            outside.join("a.rs"),
            &Cancellation::new(),
            reply,
        );
        assert_eq!(heard.try_recv().unwrap(), Err(LanguageError::NoServer));
    }
}
