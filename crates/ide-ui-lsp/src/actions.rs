//! Code actions (E82): a lightbulb in the line number column of the cursor's line once the server has actions for the
//! place, asked for after the cursor rests and dropped on the next keystroke; ⌥⌘A, the Editor menu, the context menu
//! and the bulb list them as a menu at the cursor, the preferred first. Choosing one applies its edit through `apply`,
//! bound to the revision it was made for (R21), and runs its command on the server.

use crate::EditorSerial;
use ide_document::Revision;
use std::ops::Range;
use std::time::Duration;

use ide_lsp::lsp_types::{CodeAction, CodeActionKind, CodeActionOrCommand, Command, Diagnostic, Range as LspRange};
use ide_lsp::offsets as text;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSMenu, NSMenuItem, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use crate::LspState;
use crate::editor::{Editor, state_of};
use crate::held::actions::{CodeActions, Found, Shown};
use crate::held::commands::Asked;
use crate::host as editor;
use crate::servers::{server_by_id, server_of, servers_of};
use ide_ui_common::paint;
use ide_ui_common::util::{guarded, main_after, main_on_run_loop, main_soon, ns};

/// How long the cursor rests before the server is asked whether the place has actions.
const REST: Duration = Duration::from_millis(400);

/// Which actions a menu lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Everything for the place except source actions, as "Schnellkorrektur …" and the bulb show them.
    Fixes,
    /// The refactorings the server offers for the place.
    Refactor,
    /// The actions on the whole file, such as organising its imports.
    Source,
}

impl Kind {
    fn only(self) -> Option<Vec<CodeActionKind>> {
        match self {
            Kind::Fixes => None,
            Kind::Refactor => Some(vec![CodeActionKind::REFACTOR]),
            Kind::Source => Some(vec![CodeActionKind::SOURCE]),
        }
    }

    fn admits(self, action: &CodeActionOrCommand) -> bool {
        let kind = match action {
            CodeActionOrCommand::Command(_) => return self == Kind::Fixes,
            CodeActionOrCommand::CodeAction(action) => action.kind.as_ref().map_or("", |k| k.as_str()),
        };
        let within = |family: &str| kind == family || kind.starts_with(&format!("{family}."));
        match self {
            Kind::Fixes => !within("source"),
            Kind::Refactor => within("refactor"),
            Kind::Source => within("source"),
        }
    }
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Chooser` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECodeActionChooser"]
    pub(crate) struct Chooser;

    unsafe impl NSObjectProtocol for Chooser {}

    impl Chooser {
        #[unsafe(method(ideCodeAction:))]
        fn code_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let tag = sender
                    .and_then(|s| s.downcast_ref::<NSMenuItem>())
                    .map_or(-1, |item| item.tag());
                if let Ok(index) = usize::try_from(tag) {
                    choose(&editor::state(), index);
                }
            });
        }

        #[unsafe(method(ideBulb:))]
        fn bulb(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let serial = sender
                    .and_then(|s| s.downcast_ref::<NSButton>())
                    .map_or(0, |button| button.tag());
                if let Some(view) = u64::try_from(serial).ok().map(crate::EditorSerial::new).and_then(editor::find_editor) {
                    open(&state_of(&*view), &*view, Kind::Fixes);
                }
            });
        }
    }
);

/// The target of the menus and bulbs of `actions`, made when there is none yet.
fn chooser(actions: &CodeActions, mtm: MainThreadMarker) -> Retained<NSObject> {
    actions
        .chooser
        .borrow_mut()
        .get_or_insert_with(|| {
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            let chooser: Retained<Chooser> = unsafe { msg_send![Chooser::alloc(mtm), init] };
            chooser.into_super()
        })
        .clone()
}

/// The cursor's place: its selection in UTF-16 code units and the line it is on.
fn place(view: &dyn Editor) -> (Range<usize>, usize) {
    let selection = view.selectedRange();
    let range = selection.location..selection.location + selection.length;
    let document = view.document();
    let text = document.text();
    let line = text
        .utf16_to_byte(range.start.min(text.len_utf16()))
        .map_or(0, |byte| text.line_of(byte));
    (range, line)
}

/// The cursor moved or the text changed: questions under way end, the bulb goes unless it is still for the place,
/// and a rest asks again. A menu the user asked for at this very place still opens: the editor tells of a move only
/// after it, and new diagnostics count as one.
pub(crate) fn moved(state: &LspState, view: &dyn Editor) {
    let (range, line) = place(view);
    let revision = view.document().revision();
    let gone = {
        let Ok(mut view_state) = view.lsp().try_borrow_mut() else {
            // Moved from inside code that holds the state: the move counts once that code is done.
            view.later(objc2::sel!(ideActionsMoved), 0.0);
            return;
        };
        let actions = &mut view_state.actions;
        if !actions.awaits_menu(revision, &range) {
            actions.menu = None;
            actions.asked += 1;
            for ticket in actions.tickets.drain(..) {
                ticket.cancel();
            }
        }
        actions
            .found
            .take_if(|found| found.revision != revision || found.line != line)
            .is_some()
    };
    if gone {
        view.redraw_gutter();
    }
    rest(state, view);
}

/// Has the bulb ask for the fixes of the cursor's place once it rested.
fn rest(state: &LspState, view: &dyn Editor) {
    let (serial, waiting) = {
        let mut view_state = view.lsp().borrow_mut();
        let until = std::time::Instant::now() + REST;
        (
            view_state.serial,
            view_state.actions.rest_until.replace(until).is_some(),
        )
    };
    if server_of(state, view).is_none() {
        view.lsp().borrow_mut().actions.rest_until = None;
        return;
    }
    if !waiting {
        main_after(REST, move || rested(serial));
    }
}

/// New diagnostics can bring fixes that a server still busy analysing had none for when the cursor came to rest, so
/// the bulb asks again after the same rest.
pub(crate) fn diagnostics_changed(view: &dyn Editor) {
    moved(&state_of(view), view);
}

/// The timer of the editor `serial` fired: it asks for the fixes of the cursor's place once the cursor rested, and
/// waits on while it still moves.
fn rested(serial: EditorSerial) {
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    let Some(until) = view.lsp().borrow().actions.rest_until else {
        return;
    };
    let now = std::time::Instant::now();
    if now < until {
        main_after(until - now, move || rested(serial));
        return;
    }
    view.lsp().borrow_mut().actions.rest_until = None;
    request(&state_of(&*view), &*view, Kind::Fixes, false);
}

/// The diagnostics of the server of slot `source` that touch `range`, with their ranges where their text is now.
fn diagnostics(view: &dyn Editor, range: &Range<usize>, source: u64) -> Vec<Diagnostic> {
    let state = view.lsp().borrow();
    let document = view.document();
    let text = document.text();
    state
        .marks
        .iter()
        .filter(|mark| mark.item.source == source)
        .filter(|mark| mark.range().start <= range.end && range.start <= mark.range().end)
        .filter_map(|mark| {
            let at = mark.range();
            let mut diagnostic = mark.item.diagnostic.clone();
            diagnostic.range = LspRange::new(text::position(text, at.start)?, text::position(text, at.end)?);
            Some(diagnostic)
        })
        .collect()
}

/// The actions every server of an editor offered for one question, with the slot each came from (E140), and how many
/// servers have yet to answer.
struct Gathered {
    actions: Vec<CodeActionOrCommand>,
    origins: Vec<u64>,
    waiting: usize,
    /// The open editors as the servers were asked.
    asked: Asked,
}

impl Gathered {
    /// The answers so far; after a panic halfway through adding one, the actions and the slots they came from are cut
    /// to the same length.
    fn locked(gathered: &std::sync::Mutex<Gathered>) -> std::sync::MutexGuard<'_, Gathered> {
        use ide_core::LockRepairing;
        gathered.lock_repairing("code actions", |gathered| {
            let both = gathered.actions.len().min(gathered.origins.len());
            gathered.actions.truncate(both);
            gathered.origins.truncate(both);
        })
    }
}

/// Asks every server of `view` for the actions of `kind` at the cursor; `show` lists them in a menu once all answered.
fn request(state: &LspState, view: &dyn Editor, kind: Kind, show: bool) {
    let servers = servers_of(state, view);
    if servers.is_empty() {
        return;
    }
    let (range, line) = place(view);
    let revision = view.document().revision();
    let span = {
        let document = view.document();
        text::position(document.text(), range.start).zip(text::position(document.text(), range.end))
    };
    let Some((start, end)) = span else { return };
    let (serial, asked) = {
        let state = view.lsp().borrow();
        (state.serial, state.actions.asked)
    };
    let gathered = std::sync::Arc::new(std::sync::Mutex::new(Gathered {
        actions: Vec::new(),
        origins: Vec::new(),
        waiting: servers.len(),
        asked: Asked::now(),
    }));
    for (origin, server, uri) in servers {
        let diagnostics = diagnostics(view, &range, origin);
        let shared = gathered.clone();
        let found_range = range.clone();
        let started = server.code_actions(
            &uri,
            LspRange::new(start, end),
            diagnostics,
            kind.only(),
            move |answer| {
                main_soon(move || {
                    arrived(
                        serial,
                        asked,
                        revision,
                        (kind, show, line, found_range),
                        origin,
                        answer,
                        &shared,
                    );
                });
            },
        );
        match started {
            Ok(ticket) => {
                let actions = &mut view.lsp().borrow_mut().actions;
                actions.tickets.push(ticket);
                if show {
                    actions.menu = Some((revision, range.clone()));
                }
            }
            Err(error) => {
                if show {
                    ide_ui_common::diag::report("code actions", error);
                }
                {
                    Gathered::locked(&gathered).waiting -= 1;
                }
            }
        }
    }
}

/// One server's answer to a question of `request`; the last one shows them all.
fn arrived(
    serial: EditorSerial,
    asked: u64,
    revision: Revision,
    (kind, show, line, range): (Kind, bool, usize, Range<usize>),
    origin: u64,
    answer: Result<Vec<CodeActionOrCommand>, ide_lsp::Error>,
    gathered: &std::sync::Arc<std::sync::Mutex<Gathered>>,
) {
    let done = {
        let mut gathered = Gathered::locked(gathered);
        gathered.waiting = gathered.waiting.saturating_sub(1);
        match answer {
            Ok(actions) => {
                gathered.origins.extend(std::iter::repeat_n(origin, actions.len()));
                gathered.actions.extend(actions);
            }
            Err(error) if show => ide_ui_common::diag::report("code actions", error),
            Err(_) => {}
        }
        gathered.waiting == 0
    };
    if !done {
        return;
    }
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    let current = view.lsp().borrow().actions.asked == asked;
    if !current || view.document().revision() != revision {
        return;
    }
    let (actions, origins, known) = {
        let gathered = Gathered::locked(gathered);
        (
            gathered.actions.clone(),
            gathered.origins.clone(),
            gathered.asked.clone(),
        )
    };
    if kind == Kind::Fixes {
        let found = Found {
            revision,
            line,
            range,
            actions: actions.clone(),
            origins: origins.clone(),
            asked: known.clone(),
        };
        view.lsp().borrow_mut().actions.found = Some(found);
        view.redraw_gutter();
    }
    if show {
        view.lsp().borrow_mut().actions.menu = None;
        present(&state_of(&*view), &*view, kind, actions, origins, known);
    }
}

/// Lists the actions of `kind` at the cursor in a menu there, as ⌥⌘A, the menu items and the bulb do.
pub(crate) fn open(state: &LspState, view: &dyn Editor, kind: Kind) {
    let (range, _) = place(view);
    let revision = view.document().revision();
    let known = {
        let view_state = view.lsp().borrow();
        view_state
            .actions
            .found
            .as_ref()
            .filter(|found| kind == Kind::Fixes && found.revision == revision && found.range == range)
            .map(|found| (found.actions.clone(), found.origins.clone(), found.asked.clone()))
    };
    match known {
        Some((actions, origins, asked)) => present(state, view, kind, actions, origins, asked),
        None => request(state, view, kind, true),
    }
}

/// The actions of `kind` among `actions`, the preferred first, each with its origin. The fixes leave out the disabled
/// ones, as the protocol asks of a bulb's menu; a menu of refactorings shows them greyed out with their reason.
fn ordered(kind: Kind, actions: Vec<(u64, CodeActionOrCommand)>) -> Vec<(u64, CodeActionOrCommand)> {
    let preferred = |(_, action): &(u64, CodeActionOrCommand)| {
        matches!(
            action,
            CodeActionOrCommand::CodeAction(CodeAction {
                is_preferred: Some(true),
                ..
            })
        )
    };
    let (mut first, rest): (Vec<_>, Vec<_>) = actions
        .into_iter()
        .filter(|(_, action)| kind.admits(action))
        .filter(|(_, action)| kind != Kind::Fixes || !disabled(action))
        .partition(preferred);
    first.extend(rest);
    first
}

fn disabled(action: &CodeActionOrCommand) -> bool {
    matches!(
        action,
        CodeActionOrCommand::CodeAction(CodeAction { disabled: Some(_), .. })
    )
}

fn title(action: &CodeActionOrCommand) -> &str {
    match action {
        CodeActionOrCommand::Command(command) => &command.title,
        CodeActionOrCommand::CodeAction(action) => &action.title,
    }
}

/// Shows `actions`, which the servers were `asked` for, as a menu at the cursor of `view`; a menu with nothing to choose says so, greyed out.
fn present(
    state: &LspState,
    view: &dyn Editor,
    kind: Kind,
    actions: Vec<CodeActionOrCommand>,
    origins: Vec<u64>,
    asked: Asked,
) {
    let mtm = view.mtm();
    let (origins, actions): (Vec<u64>, Vec<CodeActionOrCommand>) =
        ordered(kind, origins.into_iter().zip(actions).collect())
            .into_iter()
            .unzip();
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(""));
    menu.setAutoenablesItems(false);
    let target = chooser(&state.code_actions, mtm);
    for (index, action) in actions.iter().enumerate() {
        let item = ide_ui_common::util::tagged(
            mtm,
            title(action),
            sel!(ideCodeAction:),
            "",
            isize::try_from(index).unwrap_or(-1),
        );
        ide_ui_common::util::set_target(&item, &target);
        if let CodeActionOrCommand::CodeAction(CodeAction {
            disabled: Some(disabled),
            ..
        }) = action
        {
            item.setEnabled(false);
            item.setToolTip(Some(&ns(&disabled.reason)));
        }
        menu.addItem(&item);
    }
    if actions.is_empty() {
        let none = ide_ui_common::util::item(mtm, t("Keine Aktionen"), None, "");
        none.setEnabled(false);
        menu.addItem(&none);
    }
    let caret = view.selectedRange().location;
    let at = crate::hover::rect_of(view, caret..caret).map_or(NSPoint::new(0.0, 0.0), |rect| {
        NSPoint::new(rect.origin.x, rect.origin.y + rect.size.height)
    });
    let shown = Shown {
        serial: view.lsp().borrow().serial,
        revision: view.document().revision(),
        actions,
        origins,
        asked,
        menu: menu.clone(),
    };
    let serial = shown.serial;
    *state.code_actions.shown.borrow_mut() = Some(shown);
    // A tracking menu takes the keyboard even from the app in front, which a self-test must never do
    // (docs/development.md); the scenario chooses from the menu it built instead.
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some() {
        return;
    }
    // A menu tracks in a run loop of its own; from a dispatch callback it would hold up every other one until it
    // closed, the server's answers included.
    main_on_run_loop(move || {
        let menu = editor::state()
            .code_actions
            .shown
            .borrow()
            .as_ref()
            .filter(|s| s.serial == serial)
            .map(|s| s.menu.clone());
        if let (Some(menu), Some(view)) = (menu, editor::find_editor(serial)) {
            menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(&view));
        }
    });
}

/// The user chose item `index` of the menu `state` shows.
fn choose(state: &LspState, index: usize) {
    let chosen = state.code_actions.shown.borrow().as_ref().and_then(|shown| {
        let origin = shown.origins.get(index).copied().unwrap_or(0);
        let action = shown.actions.get(index)?.clone();
        Some((shown.serial, shown.revision, action, origin, shown.asked.clone()))
    });
    let Some((serial, revision, action, origin, asked)) = chosen else {
        return;
    };
    let Some(view) = editor::find_editor(serial) else {
        return;
    };
    match action {
        CodeActionOrCommand::Command(command) => execute(state, &*view, origin, &command),
        CodeActionOrCommand::CodeAction(action) if action.edit.is_none() && action.data.is_some() => {
            resolve(state, &*view, origin, revision, action, asked);
        }
        CodeActionOrCommand::CodeAction(action) => perform(state, &*view, origin, revision, &action, asked),
    }
}

/// Asks the server for the edit of `action`, which it computes only once chosen, and performs it; one that computes none
/// then leaves the action as it was `asked` for.
fn resolve(state: &LspState, view: &dyn Editor, origin: u64, revision: Revision, action: CodeAction, asked: Asked) {
    let Some((server, uri)) = server_by_id(state, view, origin).or_else(|| server_of(state, view)) else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let unresolved = action.clone();
    let now = Asked::now();
    let started = server.resolve_code_action(&uri, action, move |answer| {
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            match answer {
                Ok(action) => perform(&state_of(&*view), &*view, origin, revision, &action, now),
                Err(error) => failed(error.to_string()),
            }
        });
    });
    match started {
        Ok(_) => {}
        Err(ide_lsp::Error::Unsupported(_)) => perform(state, view, origin, revision, &unresolved, asked),
        Err(error) => failed(error.to_string()),
    }
}

/// Applies the edit of `action`, made for `revision` of `view`'s text and the editors as they were `asked`, then runs its
/// command.
fn perform(state: &LspState, view: &dyn Editor, origin: u64, revision: Revision, action: &CodeAction, asked: Asked) {
    if view.document().revision() != revision {
        failed(t("Die Datei hat sich inzwischen geändert").to_string());
        return;
    }
    let Some(edit) = &action.edit else {
        if let Some(command) = &action.command {
            execute(state, view, origin, command);
        }
        return;
    };
    let Some(folder) = view.project_root() else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let command = action.command.clone();
    crate::edits::apply_kept(
        state,
        &folder,
        edit,
        true,
        Some(asked),
        move |applied, _| match applied {
            Err(failure) => failed(failure.message),
            Ok(()) => {
                if let (Some(command), Some(view)) = (command, editor::find_editor(serial)) {
                    execute(&state_of(&*view), &*view, origin, &command);
                }
            }
        },
    );
}

/// Runs `command` on the server; edits it makes come back as `workspace/applyEdit`.
fn execute(state: &LspState, view: &dyn Editor, origin: u64, command: &Command) {
    let Some((server, _)) = server_by_id(state, view, origin).or_else(|| server_of(state, view)) else {
        return;
    };
    let arguments = command.arguments.clone().unwrap_or_default();
    let running = crate::edits::command_sent(state, &server);
    let started = server.execute_command(&command.command, arguments, move |answer| {
        crate::edits::command_over(running);
        if let Err(error) = answer {
            main_soon(move || failed(error.to_string()));
        }
    });
    if let Err(error) = started {
        failed(error.to_string());
    }
}

/// Tells the user that a server's change was not applied, and why.
pub(crate) fn failed(message: String) {
    ide_ui_common::diag::report("code action", &message);
    main_on_run_loop(move || {
        if let Some(mtm) = MainThreadMarker::new() {
            ide_ui_common::alert::warn(mtm, t("Änderung nicht angewandt"), &message);
        }
    });
}

/// Whether the menu command `action` can run in `view`, for the code action commands; `None` for every other one.
pub(crate) fn validate(state: &LspState, view: &dyn Editor, action: objc2::runtime::Sel) -> Option<bool> {
    [sel!(ideQuickFix:), sel!(ideRefactor:), sel!(ideSourceActions:)]
        .contains(&action)
        .then(|| {
            server_of(state, view)
                .is_some_and(|(server, _)| server.capabilities().is_some_and(|c| c.code_action_provider.is_some()))
        })
}

/// The line the bulb is on, if the place of the cursor has actions to offer.
pub fn bulb_line(view: &dyn Editor) -> Option<usize> {
    let state = view.lsp().try_borrow().ok()?;
    let found = state.actions.found.as_ref()?;
    let offers = found
        .actions
        .iter()
        .any(|action| Kind::Fixes.admits(action) && !disabled(action));
    (offers && found.revision == view.document().revision()).then_some(found.line)
}

/// Puts the bulb of `view` into `row` of the line number column `gutter`, the rectangle of the number it covers, or
/// hides it without one; the column calls it whenever it draws.
pub fn place_bulb(view: &dyn Editor, gutter: &NSView, row: Option<NSRect>) {
    let existing = view.lsp().borrow().actions.bulb.clone();
    let Some(row) = row else {
        if let Some(bulb) = existing {
            bulb.setHidden(true);
        }
        return;
    };
    let bulb = existing.unwrap_or_else(|| {
        let bulb = make_bulb(&state_of(view).code_actions, view);
        view.lsp().borrow_mut().actions.bulb = Some(bulb.clone());
        bulb
    });
    if !bulb.isDescendantOf(gutter) {
        gutter.addSubview(&bulb);
    }
    let side = row.size.height.min(16.0);
    let right = row.origin.x + row.size.width;
    let frame = NSRect::new(
        NSPoint::new((right - side).max(0.0), row.origin.y + (row.size.height - side) / 2.0),
        NSSize::new(side, side),
    );
    if bulb.frame() != frame {
        bulb.setFrame(frame);
    }
    bulb.setHidden(false);
}

/// The bulb of `view`, aimed at the chooser of `actions`.
fn make_bulb(actions: &CodeActions, view: &dyn Editor) -> Retained<NSButton> {
    let mtm = view.mtm();
    let target = chooser(actions, mtm);
    let label = t("Aktionen für diese Stelle");
    let bulb = ide_ui_common::util::symbol_button(
        mtm,
        "lightbulb",
        label,
        ide_ui_common::style::symbol::INLINE,
        Some(&target),
        sel!(ideBulb:),
    );
    ide_ui_common::util::set_label(&bulb, Some(label));
    bulb.setContentTintColor(Some(&paint::yellow()));
    bulb.setTag(isize::try_from(view.lsp().borrow().serial.get()).unwrap_or(0));
    bulb
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::*;

    #[test]
    fn actions_a_panic_left_without_their_slots_are_cut_to_match() {
        let gathered = Arc::new(Mutex::new(Gathered {
            actions: Vec::new(),
            origins: Vec::new(),
            waiting: 2,
            asked: Asked::default(),
        }));
        let held = Arc::clone(&gathered);
        let _ = std::thread::spawn(move || {
            let mut gathered = held.lock().unwrap();
            gathered.origins.extend([1, 1]);
            panic!("before the actions came along");
        })
        .join();
        let gathered = Gathered::locked(&gathered);
        assert!(gathered.origins.is_empty() && gathered.actions.is_empty());
        assert_eq!(gathered.waiting, 2);
    }

    #[test]
    fn the_fixes_leave_out_disabled_actions_that_refactorings_show() {
        let action = |title: &str, kind: &str, disabled: bool| {
            CodeActionOrCommand::CodeAction(CodeAction {
                title: title.into(),
                kind: Some(CodeActionKind::from(kind.to_string())),
                disabled: disabled.then(|| ide_lsp::lsp_types::CodeActionDisabled {
                    reason: "Nothing to extract here".into(),
                }),
                ..CodeAction::default()
            })
        };
        let offered = || {
            vec![
                (1, action("Remove unused declaration", "quickfix", false)),
                (1, action("Extract to type alias", "refactor.extract", true)),
                (1, action("Move to a new file", "refactor.move", false)),
            ]
        };
        let titles = |kind| -> Vec<String> {
            ordered(kind, offered())
                .iter()
                .map(|(_, a)| title(a).to_string())
                .collect()
        };
        assert_eq!(titles(Kind::Fixes), ["Remove unused declaration", "Move to a new file"]);
        assert_eq!(titles(Kind::Refactor), ["Extract to type alias", "Move to a new file"]);
    }
}
