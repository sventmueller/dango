//! Code lenses (E372): asked for with the other questions about the whole document after a pause in typing and when a
//! server asks for a refresh, completed with `codeLens/resolve` where the server leaves their commands out, and shown
//! above their lines. A click runs the lens's command on its server. On by default, off in the settings.

use std::sync::{Arc, Mutex};

use ide_core::LockRepairing;
use ide_core::settings::{Settings, keys};
use ide_document::Revision;
use ide_lsp::Lens;
use ide_lsp::lsp_types::{Command, Location};
use splat_i18n::tf;

use super::{LspState, server_by_id, servers_of};
use crate::EditorSerial;
use crate::editor::{Editor, LensLine, LensPart};
use ide_ui_common::util::main_soon;

/// The most lenses resolved for one answer; a server that sends more shows only those it completed itself beyond.
const RESOLVED_AT_MOST: usize = 400;

/// What the code lenses of one editor are doing.
#[derive(Default)]
pub(crate) struct State {
    /// Counts questions, so that an answer to an older one is dropped.
    asked: u64,
    /// Whether the editor shows any.
    shown: bool,
}

/// Whether editors show code lenses, as the user last chose.
pub fn enabled() -> bool {
    Settings::load_user().get(&keys::CODE_LENS)
}

/// Whether the editors of `state` show code lenses, as the user last chose; read once and again after a change.
fn enabled_in(state: &LspState) -> bool {
    if let Some(on) = state.code_lens_on.get() {
        return on;
    }
    let on = Settings::load_user().get(&keys::CODE_LENS);
    state.code_lens_on.set(Some(on));
    on
}

/// Turns code lenses on or off and remembers the choice; every editor follows it through [`settings_changed`], which
/// the app calls on every change of a setting.
pub fn set_enabled(on: bool) {
    let mut settings = Settings::load_user();
    if let Err(error) = settings.set(&keys::CODE_LENS, &on) {
        ide_ui_common::diag::report("saving the code lens setting", error);
    }
}

/// The setting changed, here or on another Mac: every editor of `state` follows it.
pub fn settings_changed(state: &LspState) {
    state.code_lens_on.set(None);
    for view in crate::host::all_editors() {
        request(&*view);
    }
}

/// Takes the lenses of `view` away, if it shows any.
fn clear(view: &dyn Editor) {
    let shown = std::mem::take(&mut view.lsp().borrow_mut().lens.shown);
    if shown {
        view.set_code_lenses(Vec::new());
    }
}

/// Asks the first server of `view` that offers lenses for those of its document, or takes them away where they are
/// off or no server offers them.
pub(crate) fn request(view: &dyn Editor) {
    let state = crate::state_of(view);
    request_in(&state, view);
}

pub(crate) fn request_in(state: &LspState, view: &dyn Editor) {
    if !enabled_in(state) {
        return clear(view);
    }
    let Some((slot, server, uri)) = servers_of(state, view)
        .into_iter()
        .find(|(_, server, _)| server.offers("codeLensProvider", "textDocument/codeLens"))
    else {
        return clear(view);
    };
    let revision = view.document().revision();
    let (serial, asked) = {
        let mut view_state = view.lsp().borrow_mut();
        view_state.lens.asked += 1;
        (view_state.serial, view_state.lens.asked)
    };
    let resolves = server.resolves_code_lenses();
    let resolver = server.clone();
    let asked_uri = uri.clone();
    let _ = server.code_lenses(&uri, move |answer| {
        let Ok(lenses) = answer else { return };
        let question = Question {
            serial,
            slot,
            asked,
            revision,
        };
        if resolves && lenses.iter().any(|lens| lens.command.is_none()) {
            resolve_all(&resolver, &asked_uri, lenses, question);
        } else {
            main_soon(move || arrived(question, &lenses));
        }
    });
}

/// Which question an answer belongs to.
#[derive(Clone, Copy)]
struct Question {
    serial: EditorSerial,
    /// The slot of the server that answered, which runs the lenses' commands.
    slot: u64,
    asked: u64,
    revision: Revision,
}

/// Resolves the lenses of `lenses` that lack a command, on the server's threads, and shows them once each answered;
/// those it completed itself show at once.
fn resolve_all(server: &ide_lsp::Server, uri: &ide_lsp::lsp_types::Uri, lenses: Vec<Lens>, question: Question) {
    let early: Vec<Lens> = lenses.iter().filter(|lens| lens.command.is_some()).cloned().collect();
    main_soon(move || arrived(question, &early));
    let open: Vec<usize> = (0..lenses.len())
        .filter(|&i| lenses[i].command.is_none())
        .take(RESOLVED_AT_MOST)
        .collect();
    let asked: Vec<(usize, Lens)> = open.iter().map(|&index| (index, lenses[index].clone())).collect();
    let gathered = Arc::new(Mutex::new((lenses, open.len())));
    for (index, lens) in asked {
        let gathered = gathered.clone();
        let done = move |answer: Result<Lens, ide_lsp::Error>| {
            let mut held = gathered.lock_repairing("code lenses", |held| held.1 = 0);
            if let Ok(resolved) = answer
                && let Some(slot) = held.0.get_mut(index)
            {
                *slot = resolved;
            }
            held.1 = held.1.saturating_sub(1);
            if held.1 == 0 {
                let all = std::mem::take(&mut held.0);
                main_soon(move || arrived(question, &all));
            }
        };
        let done = Arc::new(Mutex::new(Some(done)));
        let on_answer = done.clone();
        let sent = server.resolve_code_lens(uri, &lens, move |answer| {
            if let Some(done) = on_answer.lock_or_reset("code lens answer").take() {
                done(answer);
            }
        });
        if let Err(error) = sent
            && let Some(done) = done.lock_or_reset("code lens answer").take()
        {
            done(Err(error));
        }
    }
}

/// Whether an answer to question `asked` about revision `revision` is the one the editor waits for: the latest
/// question, and no edit since.
fn current(latest: u64, asked: u64, revision: Revision, now: Revision) -> bool {
    latest == asked && revision == now
}

/// The rows the lenses `lenses` make, by line, each lens with a command; `run` makes what a click on one does.
fn rows(lenses: &[Lens], run: impl Fn(&Command) -> std::rc::Rc<dyn Fn()>) -> Vec<LensLine> {
    let mut rows: Vec<LensLine> = Vec::new();
    let mut sorted: Vec<&Lens> = lenses.iter().filter(|lens| lens.command.is_some()).collect();
    sorted.sort_by_key(|lens| (lens.range.start.line, lens.range.start.character));
    for lens in sorted {
        let Some(command) = &lens.command else { continue };
        let line = usize::try_from(lens.range.start.line).unwrap_or(usize::MAX);
        let part = LensPart {
            title: command.title.clone(),
            run: (!command.command.is_empty()).then(|| run(command)),
        };
        match rows.last_mut() {
            Some(row) if row.line == line => row.parts.push(part),
            _ => rows.push(LensLine {
                line,
                parts: vec![part],
            }),
        }
    }
    rows
}

/// The lenses of `question` arrived: they show unless a newer question or an edit came since.
fn arrived(question: Question, lenses: &[Lens]) {
    let Some(view) = crate::host::find_editor(question.serial) else {
        return;
    };
    let latest = view.lsp().borrow().lens.asked;
    if !current(latest, question.asked, question.revision, view.document().revision()) || !enabled() {
        return;
    }
    let (serial, slot) = (question.serial, question.slot);
    let rows = rows(lenses, |command| {
        let command = command.clone();
        std::rc::Rc::new(move || run(serial, slot, &command))
    });
    view.lsp().borrow_mut().lens.shown = !rows.is_empty();
    view.set_code_lenses(rows);
}

/// Runs `command` of a lens on the server of slot `slot` of the editor `serial`; a command the server does not carry
/// out, such as one only another editor knows, says so.
fn run(serial: EditorSerial, slot: u64, command: &Command) {
    let Some(view) = crate::host::find_editor(serial) else {
        return;
    };
    if command.command == ide_lsp::SHOW_REFERENCES {
        return show_references(&*view, command);
    }
    let Some((server, _)) = server_by_id(&crate::state_of(&*view), &*view, slot) else {
        return;
    };
    let offered = server
        .capabilities()
        .and_then(|c| c.execute_command_provider)
        .is_some_and(|provider| provider.commands.contains(&command.command));
    if !offered {
        say(tf("Der Sprachserver führt „{}“ nicht selbst aus.", &[&command.title]));
        return;
    }
    let title = command.title.clone();
    let sent = server.execute_command(
        &command.command,
        command.arguments.clone().unwrap_or_default(),
        move |answer| {
            if let Err(error) = answer {
                ide_ui_common::diag::report("running a code lens", format!("{title}: {error}"));
            }
        },
    );
    if let Err(error) = sent {
        say(error.to_string());
    }
}

/// Lists the places `command` carries as its third argument, as rust-analyzer's implementation lenses ask the client to.
fn show_references(view: &dyn Editor, command: &Command) {
    let places = (command.arguments.as_ref())
        .and_then(|arguments| arguments.get(2).cloned())
        .and_then(|places| serde_json::from_value::<Vec<Location>>(places).ok());
    match places {
        Some(places) => crate::navigate::show_places(view, &command.title, places),
        None => say(tf("Der Sprachserver führt „{}“ nicht selbst aus.", &[&command.title])),
    }
}

/// Tells the user why a lens's command did not run.
fn say(message: String) {
    ide_ui_common::diag::report("code lens", &message);
    ide_ui_common::util::main_on_run_loop(move || {
        if let Some(mtm) = objc2::MainThreadMarker::new() {
            ide_ui_common::alert::warn(mtm, splat_i18n::t("Befehl nicht ausgeführt"), &message);
        }
    });
}

#[cfg(test)]
mod tests {
    use ide_lsp::lsp_types::{Position, Range};

    use super::*;

    #[test]
    fn an_answer_counts_only_for_the_latest_question_about_the_same_text() {
        let mut document = ide_document::Document::untitled("x");
        let before = document.revision();
        assert!(current(4, 4, before, before));
        assert!(!current(5, 4, before, before), "a newer question went out");
        document
            .apply(ide_document::Edit {
                range_utf16: 0..0,
                text: "y".into(),
            })
            .unwrap();
        assert!(!current(4, 4, before, document.revision()), "the text changed");
    }

    #[test]
    fn lenses_with_a_command_make_one_row_per_line() {
        let lens = |line: u32, character: u32, title: Option<&str>| {
            let raw = serde_json::json!({
                "range": Range::new(Position::new(line, character), Position::new(line, character + 1)),
                "command": title.map(|t| Command { title: t.into(), command: "go".into(), arguments: None }),
            });
            serde_json::from_value::<serde_json::Value>(raw).unwrap()
        };
        let lenses: Vec<Lens> = [
            lens(7, 4, Some("Run")),
            lens(2, 0, Some("3 references")),
            lens(7, 0, Some("Debug")),
            lens(9, 0, None),
        ]
        .into_iter()
        .filter_map(ide_lsp::Lens::from_raw)
        .collect();
        let rows = rows(&lenses, |_| std::rc::Rc::new(|| {}));
        let shown: Vec<(usize, Vec<&str>)> = rows
            .iter()
            .map(|row| (row.line, row.parts.iter().map(|p| p.title.as_str()).collect()))
            .collect();
        assert_eq!(shown, [(2, vec!["3 references"]), (7, vec!["Debug", "Run"])]);
        assert!(rows.iter().all(|row| row.parts.iter().all(|p| p.run.is_some())));
    }
}
