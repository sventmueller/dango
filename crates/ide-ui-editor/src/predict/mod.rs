//! Edit prediction in the editor (B4, E92): after a short pause in typing the provider of the settings is asked what
//! comes next; the next keystroke cancels the question, and typing never waits for it (E25). A proposal is bound to
//! the document's revision (E24), the selection and its range, and dropped once any of them changed (Review C6). It
//! shows as ghost text after the caret (E81), with further lines in a box below, as before and after in the box for a
//! change of existing text, or as a hint "Tab: Zeile 42" for a change elsewhere. Tab takes it as one undo step, ⌥→ a
//! word of an insertion, Esc drops it; an open completion list and a snippet's tab stops come first. Only in trusted
//! folders, never for files on the exclusion list, and off per language from the status bar.

pub use ide_predict::guard;
pub mod provider;
mod shown;

use ide_ui_common::workspace_host::Trust;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_core::explain::Explained;
use ide_predict::{Error, Indent, Provider, Request};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{NSControlStateValueOff, NSControlStateValueOn, NSMenuItem, NSTextInputClient};
use objc2_foundation::NSRange;
use splat_i18n::{t, tf};

use super::EditorTextView;
use crate::followers::Turn;
use crate::prediction::links::{Barred, may_go};
use crate::prediction::model::{Kind, Proposal};
use crate::prediction::{Blocked, question};
use crate::util::{OnDrop, main_soon, ns};
use crate::view::{Follower, State};

pub use crate::prediction::{Predictions, model};
pub use shown::{ask_consent, sign_in_sheet};
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

/// How long typing pauses before the provider is asked.
const PAUSE: f64 = 0.25;

/// The tags of the menu items and the status bar's button, which all send `idePrediction:`.
const TAKE: isize = 1;
const TAKE_WORD: isize = 2;
const DROP: isize = 3;
const LANGUAGE: isize = 4;
const STATUS: isize = 5;

/// Where edit prediction stands for an editor.
enum Gate {
    /// The provider, and the project's folder.
    Ready(Arc<dyn Provider>, PathBuf),
    Blocked(Blocked, PathBuf),
    /// The file never takes part, for the reason given.
    NotHere(&'static str),
    /// Its language is switched off.
    LanguageOff,
}

/// The language id of `view`'s file, as language servers know it, and its name for the user.
pub(crate) fn language(view: &EditorTextView) -> (String, String) {
    let document = view.document();
    if let Some((language, id)) = document.path().and_then(|path| ide_lsp::Language::detect(path, &[])) {
        return (id, language.name().to_string());
    }
    match document.language() {
        Some(language) => (language.name().to_lowercase(), language.name().to_string()),
        None => ("plaintext".to_string(), t("Text").to_string()),
    }
}

fn gate(cx: &State, view: &EditorTextView) -> Gate {
    let not_here = t("Vorschläge nur in vertrauten Ordnern");
    let Some(path) = view.document().path().map(Path::to_path_buf) else {
        return Gate::NotHere(not_here);
    };
    let Some(workspace) = view.workspace() else {
        return Gate::NotHere(not_here);
    };
    let root = workspace.project_root().filter(|root| path.starts_with(root));
    let Some(root) = root.filter(|_| workspace.is_trusted()) else {
        return Gate::NotHere(not_here);
    };
    let chosen = cx.predictions().chosen();
    if model::excluded(&path, &chosen.exclude) {
        return Gate::NotHere(on_the_list());
    }
    if chosen.off_for.contains(&language(view).0) {
        return Gate::LanguageOff;
    }
    match provider::provider(cx, &root) {
        Ok(provider) => Gate::Ready(provider, root),
        Err(blocked) => Gate::Blocked(blocked, root),
    }
}

/// Why a file on the exclusion list gets no proposals.
fn on_the_list() -> &'static str {
    t("Vorschläge aus: Datei auf der Ausschlussliste")
}

/// Whether a provider is chosen at all, cheap enough for every keystroke.
fn active(predictions: &Predictions) -> bool {
    predictions.forced() || predictions.chosen().choice != model::Choice::Off
}

/// The selection of `view` in bytes of its text.
fn selection(view: &EditorTextView) -> Range<usize> {
    let range = view.selectedRange();
    let document = view.document();
    let text = document.text();
    let byte = |at: usize| text.utf16_to_byte(at.min(text.len_utf16())).unwrap_or(0);
    byte(range.location)..byte(range.location + range.length)
}

/// Byte `at` of `view`'s text in UTF-16 code units.
fn utf16(view: &EditorTextView, at: usize) -> usize {
    view.document().text().byte_to_utf16(at).unwrap_or(0)
}

/// Runs `f` while the editor's own moves and edits neither drop the proposal nor ask anew.
fn quietly<R>(view: &EditorTextView, f: impl FnOnce() -> R) -> R {
    view.ivars().predict.borrow_mut().quiet = true;
    let _quiet = OnDrop::new(|| view.ivars().predict.borrow_mut().quiet = false);
    f()
}

/// Takes the proposal away and stops the question under way.
pub(super) fn forget(view: &EditorTextView) {
    let had = {
        let mut state = view.ivars().predict.borrow_mut();
        state.questions.abort();
        state.shown.take().is_some()
    };
    if had {
        shown::clear(view);
    }
}

/// The proposal goes, and the provider is asked again once typing pauses.
pub(crate) const PROPOSAL: Follower = Follower::once(
    ide_core::signpost::name!("edit: predict"),
    Turn::Announce,
    |view: &EditorTextView, _| changed(view.cx(), view),
)
.restarting(forget);

/// The document of `view`, an editor of `cx`, changed: the proposal goes, and once typing pauses the provider is asked.
pub(crate) fn changed(cx: &State, view: &EditorTextView) {
    let had = match view.ivars().predict.try_borrow_mut() {
        Ok(mut state) if !state.quiet => {
            state.warning = None;
            state.questions.abort();
            state.shown.take().is_some()
        }
        Ok(_) => return,
        Err(_) => {
            crate::editors::once_free(view, |view| changed(view.cx(), view));
            return;
        }
    };
    if had {
        // TextKit is still processing the edit, which an attribute change of the insets must not disturb.
        let serial = view.ivars().serial;
        main_soon(move || {
            if let Some(view) = super::find_editor(serial)
                && view.ivars().predict.borrow().shown.is_none()
            {
                shown::clear(&view);
            }
        });
    }
    if active(cx.predictions()) {
        view.later(sel!(idePredict), PAUSE);
    }
}

/// Text is about to go into `view`: the proposal goes first. Typing after the kerned character of a gap costs AppKit
/// several milliseconds more than after a plain one, which the edit would otherwise pay before the proposal goes.
pub(crate) fn before_edit(view: &EditorTextView) {
    if view
        .ivars()
        .predict
        .try_borrow()
        .is_ok_and(|state| !state.quiet && state.shown.is_some())
    {
        forget(view);
    }
}

/// A command of the keyboard that no one took is about to run in `view`: one that deletes or inserts text drops the
/// proposal first, as typing does.
pub(crate) fn before_command(view: &EditorTextView, command: Sel) {
    let name = command.name().to_str().unwrap_or_default();
    if name.starts_with("delete") || name.starts_with("insert") {
        before_edit(view);
    }
}

/// The selection of `view` moved: a proposal made for another selection goes.
pub(crate) fn moved(view: &EditorTextView) {
    let stale = {
        let Ok(state) = view.ivars().predict.try_borrow() else {
            crate::editors::once_free(view, moved);
            return;
        };
        !state.quiet
            && state
                .shown
                .as_ref()
                .is_some_and(|(p, _)| p.selection != selection(view))
    };
    if stale {
        forget(view);
    }
}

/// Asks the provider about `view` once typing paused.
pub fn request(view: &EditorTextView) {
    request_in(view.cx(), view);
}

/// Asks the provider about `view` once typing paused, as `request` does, with the context at hand.
fn request_in(cx: &State, view: &EditorTextView) {
    if view.hasMarkedText() {
        view.later(sel!(idePredict), PAUSE);
        return;
    }
    if !super::multi::extra(view).is_empty() || view.ivars().predict.borrow().shown.is_some() {
        return;
    }
    let (provider, root) = match gate(cx, view) {
        Gate::Ready(provider, root) => (provider, root),
        Gate::Blocked(Blocked::Consent, _) => {
            ask_from_editor(cx, view);
            return refresh_status(cx, view);
        }
        Gate::Blocked(..) | Gate::NotHere(_) | Gate::LanguageOff => return refresh_status(cx, view),
    };
    let (request, snapshot) = {
        let document = view.document();
        let Some(path) = document.path().map(Path::to_path_buf) else {
            return;
        };
        let indent = view.ivars().indent.borrow().clone();
        let request = Request {
            path,
            language: language(view).0,
            text: String::new(),
            revision: document.revision().get(),
            selection: selection(view),
            indent: if indent.starts_with('\t') {
                Indent::Tabs
            } else {
                Indent::Spaces(u8::try_from(indent.len()).unwrap_or(4))
            },
        };
        (request, document.text().clone())
    };
    let predictions = cx.predictions();
    let exclude = predictions.chosen().exclude.clone();
    let id = predictions.next_question();
    let asked = question::Asked {
        path: request.path.clone(),
        revision: ide_document::Revision::new(request.revision),
        selection: request.selection.clone(),
    };
    let cancel = view.ivars().predict.borrow_mut().questions.start(id, asked.clone());
    let serial = view.ivars().serial;
    let from = provider.clone();
    let prepared_on = snapshot.clone();
    let reply = question::once(move |answer| {
        let prepared =
            answer.map(|predictions| Proposal::first(&prepared_on, asked.revision, asked.selection, predictions));
        main_soon(move || arrived(serial, id, from, prepared));
    });
    let check = guard::Check {
        reach: predictions.reach(),
        scans: predictions.scans(),
        scan: provider::gitleaks(),
        order: id,
    };
    let checking = crate::util::spawn("prediction-request", move || {
        if let Err(why) = may_go(&request.path, &root, &exclude) {
            drop(reply);
            return main_soon(move || held_back(serial, HeldBack::Barred(why)));
        }
        let request = Request {
            text: snapshot.to_string(),
            ..request
        };
        let revision = request.revision;
        let guard::Reach::Outside { unchecked } = check.reach else {
            return provider.predict(request, cancel, reply);
        };
        if let Some(verdict) = guard::send(request, &check, &*provider, cancel, reply) {
            main_soon(move || held_back(serial, HeldBack::Checked(revision, verdict, unchecked)));
        }
    });
    if let Err(error) = checking {
        ide_core::diag::report("asking for a prediction", error);
    }
}

/// What a look at a request said before it went out.
enum HeldBack {
    /// Its file stays on the Mac.
    Barred(Barred),
    /// The secrets check of the request at this revision gave a verdict; whether the user chose to send unchecked.
    Checked(u64, guard::Verdict, bool),
}

/// The status bar of the editor `serial` says what held its request back.
fn held_back(serial: ide_ui_common::text_view::EditorSerial, why: HeldBack) {
    let cx = crate::host::state();
    let Some(view) = super::find_editor_in(&cx, serial) else {
        return;
    };
    match why {
        HeldBack::Barred(why) => view.ivars().predict.borrow_mut().barred = Some(barred(why)),
        HeldBack::Checked(revision, verdict, unchecked) => checked(&cx, &view, revision, &verdict, unchecked),
    }
    refresh_status(&cx, &view);
}

/// Why no text of a file goes to a provider, for the status bar.
fn barred(why: Barred) -> String {
    match why {
        Barred::Outside => t("Der Pfad liegt außerhalb des Projekts.").to_string(),
        Barred::Excluded => on_the_list().to_string(),
        Barred::Unknown(Explained(why)) => why,
    }
}

/// The secrets check of a request of `view` said `verdict`: a missing gitleaks holds requests back or, once
/// the user chose to send `unchecked`, shows in the status bar, as a failed check does; a finding pauses the file there.
/// A check of an earlier `revision` than the document's adds no warning.
fn checked(cx: &State, view: &EditorTextView, revision: u64, verdict: &guard::Verdict, unchecked: bool) {
    if view.document().revision().get() != revision {
        return;
    }
    let warning = match verdict {
        guard::Verdict::NotInstalled if unchecked && !cx.predictions().told_missing.replace(true) => Some(tf(
            "Ohne gitleaks geht der Code ungeprüft hinaus. Installiere es mit „{}“.",
            &[ide_ui_git::message::INSTALL_GITLEAKS],
        )),
        guard::Verdict::Failed(problem) => Some(tf("Die Secrets-Prüfung ist fehlgeschlagen: {}", &[problem])),
        _ => None,
    };
    if warning.is_some() {
        view.ivars().predict.borrow_mut().warning = warning;
    }
}

/// The answer to question `id` of the editor `serial` came, prepared on the text it was asked about: it shows only while
/// the question is the one under way and the document still stands where it was asked.
fn arrived(
    serial: ide_ui_common::text_view::EditorSerial,
    id: u64,
    provider: Arc<dyn Provider>,
    prepared: Result<Option<Proposal>, Error>,
) {
    let cx = crate::host::state();
    let Some(view) = super::find_editor_in(&cx, serial) else {
        return;
    };
    let asked = {
        let mut state = view.ivars().predict.borrow_mut();
        let Some(asked) = state.questions.finish(id) else {
            return;
        };
        state.note = None;
        state.barred = None;
        asked
    };
    match prepared {
        Ok(Some(proposal)) => {
            let holds = {
                let document = view.document();
                document.path() == Some(asked.path.as_path())
                    && proposal.holds(document.revision(), &selection(&view), document.text())
            };
            if holds {
                show(&view, proposal, provider);
            }
        }
        Ok(None) | Err(Error::Cancelled) => {}
        Err(Error::SignIn) => view.ivars().predict.borrow_mut().note = Some(t("Copilot: Anmeldung nötig").to_string()),
        Err(Error::Unavailable(text)) => view.ivars().predict.borrow_mut().note = Some(text),
        Err(Error::Malformed(text)) => ide_core::diag::report("an edit prediction", text),
    }
    refresh_status(&cx, &view);
}

fn show(view: &EditorTextView, proposal: Proposal, provider: Arc<dyn Provider>) {
    shown::clear(view);
    shown::present(view, &proposal);
    view.ivars().predict.borrow_mut().shown = Some((proposal, provider));
}

/// The proposal on view, if it still fits the document; one that no longer does goes.
fn current(view: &EditorTextView) -> Option<(Proposal, Arc<dyn Provider>)> {
    let shown = view.ivars().predict.borrow().shown.clone()?;
    let holds = {
        let document = view.document();
        shown.0.holds(document.revision(), &selection(view), document.text())
    };
    if !holds {
        forget(view);
        return None;
    }
    Some(shown)
}

/// A command of the keyboard reached `view`: Tab, ⌥→ and Esc act on a proposal; whether one took it.
pub(crate) fn command(view: &EditorTextView, command: Sel) -> bool {
    let (tab, word, escape) = (
        command == sel!(insertTab:),
        command == sel!(moveWordRight:),
        command == sel!(cancelOperation:),
    );
    if !(tab || word || escape) {
        return false;
    }
    let Some((proposal, provider)) = current(view) else {
        return false;
    };
    if tab {
        take(view, proposal, &provider);
        true
    } else if word {
        take_word(view, &proposal, &provider)
    } else {
        forget(view);
        true
    }
}

/// Replaces UTF-16 `range` of `view` with `text` as one undoable step that flows into the document like typing, and
/// puts the caret after it in view, as typing does.
fn replace(view: &EditorTextView, range: Range<usize>, text: &str) {
    let Some(storage) = view.storage() else { return };
    crate::util::undo_step(view, || {
        let range = NSRange::new(range.start, range.end - range.start);
        let text = ns(text);
        if view.shouldChangeTextInRange_replacementString(range, Some(&text)) {
            storage.replaceCharactersInRange_withString(range, &text);
            view.didChangeText();
        }
    });
    let caret = NSRange::new(range.start + text.encode_utf16().count(), 0);
    view.setSelectedRange(caret);
    // Scrolling has TextKit 2 lay the edited line out again; without it, an undo in the same turn of the run loop that
    // shortens the text trips UIFoundation's assertion "NSTextContainer range out of document range".
    view.scrollRangeToVisible(caret);
}

/// The first Tab on a proposal elsewhere goes there and shows it; any other Tab takes it.
fn take(view: &EditorTextView, proposal: Proposal, provider: &Arc<dyn Provider>) {
    if let Kind::Elsewhere { .. } = proposal.kind {
        let at = utf16(view, proposal.range.start);
        quietly(view, || {
            view.setSelectedRange(NSRange::new(at, 0));
            view.scrollRangeToVisible(NSRange::new(at, 0));
        });
        let there = proposal.moved(view.document().text(), selection(view));
        show(view, there, provider.clone());
        return;
    }
    let range = utf16(view, proposal.range.start)..utf16(view, proposal.range.end);
    forget(view);
    quietly(view, || replace(view, range, &proposal.text));
    provider.accepted(&proposal.prediction);
    ide_ui_common::panel::announce(view.mtm(), t("Vorschlag übernommen"));
    view.later(sel!(idePredict), PAUSE);
}

/// ⌥→ takes the first word of an insertion and leaves the rest on view; whether there was one.
fn take_word(view: &EditorTextView, proposal: &Proposal, provider: &Arc<dyn Provider>) -> bool {
    let Some(word) = proposal.word().map(str::to_string) else {
        return false;
    };
    let at = utf16(view, proposal.range.start);
    forget(view);
    quietly(view, || replace(view, at..at, &word));
    let rest = {
        let document = view.document();
        proposal.rest(word.len(), document.text(), document.revision())
    };
    match rest {
        Some(rest) => show(view, rest, provider.clone()),
        None => {
            provider.accepted(&proposal.prediction);
            ide_ui_common::panel::announce(view.mtm(), t("Vorschlag übernommen"));
            view.later(sel!(idePredict), PAUSE);
        }
    }
    true
}

/// Asks once per run, from the editor, whether the chosen provider outside the Mac may get text.
fn ask_from_editor(cx: &State, view: &EditorTextView) {
    let predictions = cx.predictions();
    if predictions.asked_consent.replace(true) {
        return;
    }
    let Some(window) = view.window() else { return };
    let name = provider::name(predictions.chosen().choice);
    let serial = view.ivars().serial;
    let cx = std::rc::Rc::clone(view.cx());
    ask_consent(&window, name, move || {
        provider::consent_in(&cx);
        if let Some(view) = super::find_editor_in(&cx, serial) {
            request_in(&cx, &view);
        }
    });
}

/// Asks whether the text may go to the provider `name` unchecked while gitleaks is missing; the answer holds on this
/// Mac.
fn ask_unchecked(view: &EditorTextView, name: &str) {
    let Some(window) = view.window() else { return };
    let view = objc2::Message::retain(view);
    shown::ask_unchecked(&window, name, move || {
        provider::set_unchecked(true);
        view.later(sel!(idePredict), PAUSE);
    });
}

/// The settings or a provider's state changed: proposals that may no longer show go, and the status bars of the editors
/// of `cx` follow.
pub fn follow_settings(cx: &State) {
    for view in cx.editors().live() {
        if !matches!(gate(cx, &view), Gate::Ready(..)) {
            forget(&view);
        }
        refresh_status(cx, &view);
    }
}

/// Copilot became ready for `root`: its editors among those of `cx` ask once more.
pub(crate) fn ask_again(cx: &State, root: &Path) {
    for view in cx.editors().live() {
        if view.document().path().is_some_and(|p| p.starts_with(root)) {
            view.later(sel!(idePredict), PAUSE);
        }
    }
}

/// Turns proposals on or off for the language with id `id`.
fn toggle_language_in(cx: &State, id: &str) {
    let mut off = cx.predictions().chosen().off_for;
    if off.iter().any(|l| l == id) {
        off.retain(|l| l != id);
    } else {
        off.push(id.to_string());
        off.sort();
    }
    let mut settings = ide_core::settings::Settings::load_user();
    ide_ui_common::unsaved::kept(
        "saving the languages without edit prediction",
        settings.set(&model::OFF_FOR, &off),
    );
    provider::settings_changed_in(cx);
    crate::host::tools().prediction_changed();
}

/// A menu item or the status bar's button with `idePrediction:` was used.
pub(crate) fn perform(view: &EditorTextView, sender: Option<&AnyObject>) {
    let cx = view.cx();
    let tag = sender
        .and_then(|s| s.downcast_ref::<NSMenuItem>().map(NSMenuItem::tag))
        .or_else(|| sender.and_then(|s| s.downcast_ref::<objc2_app_kit::NSControl>().map(|c| c.tag())))
        .unwrap_or(0);
    match tag {
        TAKE | TAKE_WORD => {
            if let Some((proposal, provider)) = current(view) {
                if tag == TAKE {
                    take(view, proposal, &provider);
                } else {
                    take_word(view, &proposal, &provider);
                }
            }
        }
        DROP => forget(view),
        LANGUAGE => toggle_language_in(cx, &language(view).0),
        STATUS => status_pressed(cx, view),
        _ => {}
    }
}

/// The status bar's button: switches the language on or off where proposals can come, else leads to what is missing.
fn status_pressed(cx: &State, view: &EditorTextView) {
    let held = view.ivars().predict.borrow().held;
    match gate(cx, view) {
        Gate::Ready(..) if held.is_some() => ask_unchecked(view, held.unwrap_or_default()),
        Gate::Ready(..) | Gate::LanguageOff => toggle_language_in(cx, &language(view).0),
        Gate::Blocked(Blocked::Consent, _) => {
            cx.predictions().asked_consent.set(false);
            ask_from_editor(cx, view);
        }
        Gate::Blocked(Blocked::Missing, root) => provider::install_in(cx, &root),
        Gate::Blocked(..) => crate::host::tools().show_prediction_settings(),
        Gate::NotHere(_) => {}
    }
}

/// The menu items of edit prediction: greyed out without a proposal, the language's named after it and ticked while
/// proposals come for it; `None` for every other item.
pub(crate) fn validate(cx: &State, view: &EditorTextView, item: &NSMenuItem) -> Option<bool> {
    if item.action()? != sel!(idePrediction:) {
        return None;
    }
    let shown = view.ivars().predict.borrow().shown.clone();
    Some(match item.tag() {
        TAKE | DROP => shown.is_some(),
        TAKE_WORD => shown.is_some_and(|(p, _)| p.word().is_some()),
        LANGUAGE => {
            let (id, name) = language(view);
            item.setTitle(&ns(&tf("Vorschläge für {}", &[&name])));
            let on = !cx.predictions().chosen().off_for.contains(&id);
            item.setState(if on {
                NSControlStateValueOn
            } else {
                NSControlStateValueOff
            });
            active(cx.predictions()) && view.document().path().is_some()
        }
        _ => true,
    })
}

/// Adds edit prediction's commands to the Editor menu.
pub fn with_menu_items(mtm: MainThreadMarker, code_menu: Retained<NSMenuItem>) -> Retained<NSMenuItem> {
    let Some(menu) = code_menu.submenu() else {
        return code_menu;
    };
    let entry = |title: &str, tag: isize| crate::util::tagged(mtm, title, sel!(idePrediction:), "", tag);
    for item in [
        crate::util::separator(mtm),
        entry(t("Vorschlag übernehmen"), TAKE),
        entry(t("Wort des Vorschlags übernehmen"), TAKE_WORD),
        entry(t("Vorschlag verwerfen"), DROP),
        entry(&tf("Vorschläge für {}", &["…"]), LANGUAGE),
    ] {
        menu.addItem(&item);
    }
    code_menu
}

/// Adds the switch of edit prediction to the status bar's `stack` of `view`.
pub(crate) fn status_items(mtm: MainThreadMarker, view: &EditorTextView, stack: &objc2_app_kit::NSStackView) {
    shown::status_item(mtm, view, stack, STATUS);
    refresh_status(view.cx(), view);
}

/// What the status bar of `view` says about edit prediction, and whether its button does something.
fn status(cx: &State, view: &EditorTextView) -> (String, String, bool) {
    let predictions = cx.predictions();
    let (_, name) = language(view);
    let provider = if predictions.forced() {
        "Stub"
    } else {
        provider::name(predictions.chosen().choice)
    };
    let (note, warning, barred) = {
        let state = view.ivars().predict.borrow();
        (state.note.clone(), state.warning.clone(), state.barred.clone())
    };
    let (reach, scans) = (predictions.reach(), predictions.scans());
    let paused = reach != guard::Reach::Here && view.document().path().is_some_and(|p| scans.paused(p));
    let held = reach == (guard::Reach::Outside { unchecked: false }) && scans.missing();
    view.ivars().predict.borrow_mut().held = held.then_some(provider);
    match gate(cx, view) {
        Gate::Ready(..) if let Some(why) = barred => (why.clone(), why, false),
        Gate::Ready(..) if paused => {
            let why = t("Vorschläge pausiert: Die Datei enthält ein Secret");
            (why.to_string(), why.to_string(), false)
        }
        Gate::Ready(..) if held => (
            t("Vorschläge pausiert: gitleaks fehlt").to_string(),
            tf(
                "Ohne gitleaks prüft nichts den Code auf Secrets. Installiere es mit „{}“ oder sende ungeprüft.",
                &[ide_ui_git::message::INSTALL_GITLEAKS],
            ),
            true,
        ),
        Gate::Ready(..) => match note.or(warning) {
            Some(note) => (note.clone(), note, true),
            None => (
                provider.to_string(),
                tf("Vorschläge für {} ausschalten", &[&name]),
                true,
            ),
        },
        Gate::LanguageOff => (
            tf("{}: aus für {}", &[provider, &name]),
            tf("Vorschläge für {} einschalten", &[&name]),
            true,
        ),
        Gate::Blocked(blocked, _) => {
            let text = match blocked {
                Blocked::Off => t("Vorschläge aus").to_string(),
                Blocked::Missing => t("Copilot fehlt – installieren?").to_string(),
                Blocked::SignIn => t("Copilot: Anmeldung nötig").to_string(),
                Blocked::Consent => tf("{}: Erlaubnis nötig", &[provider]),
                Blocked::Busy(text) | Blocked::Unavailable(text) => text,
            };
            (text, t("Einstellungen …").to_string(), true)
        }
        Gate::NotHere(why) => (why.to_string(), why.to_string(), false),
    }
}

fn refresh_status(cx: &State, view: &EditorTextView) {
    let (title, tip, enabled) = status(cx, view);
    shown::set_status(view, &title, &tip, enabled);
}
