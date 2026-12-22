//! What a session view does for its input field (E7): following the shell's marks, sending what the user typed,
//! stepping through the history, and handing the keyboard back and forth.

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadOnly};
use objc2_app_kit::NSFont;

use super::model::{CONTINUATION_WAIT, Field, Phase};
use super::toggle::{FieldToggle, Look};
use super::{Focus, InputField};
use crate::TerminalView;

/// The input field of a session view, its state and what the history suggests for its text.
///
/// The field is built once and kept, so it is reached without a borrow; the state is never borrowed across a call into
/// AppKit, which may call back into the view.
pub(crate) struct FieldPart {
    input: OnceCell<InputField>,
    state: RefCell<Field>,
    toggle: FieldToggle,
    /// What the history suggests for the field's text now.
    suggestion: RefCell<Option<String>>,
    /// The suggestion is the one line meant, from the history, the next command or the only candidate, so Tab takes
    /// it; one candidate of several is left to the menu.
    sure: Cell<bool>,
    /// An `update` waits for the main thread's next turn.
    queued: Cell<bool>,
    /// The branch last read for the shell's folder, and whether a read runs.
    branch: RefCell<Option<(PathBuf, Option<String>)>>,
    asking: Cell<bool>,
}

impl FieldPart {
    pub(crate) fn new(view: u64, enabled: bool) -> FieldPart {
        FieldPart {
            input: OnceCell::new(),
            state: RefCell::new(Field::new(enabled)),
            toggle: FieldToggle::new(view),
            suggestion: RefCell::new(None),
            sure: Cell::new(false),
            queued: Cell::new(false),
            branch: RefCell::new(None),
            asking: Cell::new(false),
        }
    }

    pub(crate) fn input(&self) -> Option<&InputField> {
        self.input.get()
    }

    /// Runs `f` with the field's state, which must not call into AppKit.
    pub(crate) fn with_state<R>(&self, f: impl FnOnce(&mut Field) -> R) -> R {
        f(&mut self.state.borrow_mut())
    }

    pub(crate) fn try_state<R>(&self, f: impl FnOnce(&Field) -> R) -> Option<R> {
        self.state.try_borrow().ok().map(|state| f(&state))
    }

    pub(crate) fn set_suggestion(&self, line: Option<String>, sure: bool) {
        *self.suggestion.borrow_mut() = line;
        self.sure.set(sure);
    }

    /// What the input field's switch shows for this session.
    pub(crate) fn look(&self) -> Look {
        self.toggle.shown().unwrap_or(Look::NoIntegration)
    }

    /// Builds the field and puts it below the view, once.
    fn build(&self, view: &TerminalView) {
        if self.input.get().is_some() {
            return;
        }
        let field = InputField::new(view.mtm(), view.id());
        view.ivars().parts.add(view, field.view(), crate::parts::Place::Bottom);
        let _ = self.input.set(field);
        self.style(view);
    }

    /// The shell's marks move the field's phase, which `update_soon` then shows: `mark` is `'A'`, `'B'` or `'C'`.
    pub(crate) fn phase(&self, mark: char) {
        self.with_state(|state| match mark {
            'A' => state.prompt(),
            'B' => state.input(),
            _ => state.command_started(),
        });
    }

    /// `update` once for all marks that come before the main thread's next turn, as each would hand the keyboard
    /// over and look the branch up.
    pub(crate) fn update_soon(&self, view: &TerminalView) {
        if self.queued.replace(true) {
            return;
        }
        let id = view.id();
        ide_ui_common::util::main_soon(move || {
            if let Some(view) = crate::find(id) {
                let field = &view.ivars().field;
                field.queued.set(false);
                field.update(&view);
            }
        });
    }

    /// Shows or hides the field as the shell and the screen now are; a field that shows takes the keyboard from the
    /// terminal, one that hides gives it back.
    pub(crate) fn update(&self, view: &TerminalView) {
        let full_screen = view
            .with_session(|session| session.input_modes().alternate_screen)
            .unwrap_or(false);
        let terminal_has_keys = view.window().and_then(|w| w.firstResponder()).is_some_and(|responder| {
            let responder: &objc2::runtime::AnyObject = &responder;
            let own: &objc2::runtime::AnyObject = view;
            std::ptr::eq(responder, own)
        });
        let (look, visible) = self.with_state(|state| {
            state.full_screen = full_screen;
            let integration = state.phase != Phase::Unknown;
            (Look::of(state.enabled, integration, full_screen), state.visible())
        });
        self.toggle.show(look);
        if visible {
            self.build(view);
        }
        let mut give_back = false;
        if let Some(field) = self.input()
            && visible != field.is_visible()
        {
            if !visible && field.has_focus() {
                give_back = true;
            }
            let focus = if terminal_has_keys { Focus::Take } else { Focus::Leave };
            field.set_visible(visible, focus);
        }
        if give_back && let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
        self.hide_prompt(view);
        let shown = self.shown();
        let menu = &view.ivars().menu;
        if shown == menu.raw_is_open() {
            menu.close_quietly();
        }
        if shown {
            self.show_context(view);
            self.text_changed(view);
        }
        view.ivars().raw.suggest(view);
    }

    /// Has the own core leave the live prompt out of the view while the field stands in for it; copy mode moves over
    /// the rows as the shell printed them, so it shows them all.
    pub(crate) fn hide_prompt(&self, view: &TerminalView) {
        let hide = self.with_state(|state| state.enabled && !state.raw) && !view.in_copy_mode();
        if view.with_session(|session| session.hide_live_prompt(hide)) == Some(true) {
            let id = view.id();
            ide_ui_common::util::main_soon(move || {
                if let Some(view) = crate::find(id) {
                    view.refresh_now();
                }
            });
        }
    }

    /// The chips above the field show the folder the shell reported and the branch of its repository.
    /// The branch is the one last read for the folder, and is read again off the main thread, one read at a time.
    fn show_context(&self, view: &TerminalView) {
        let cwd = view.cwd();
        let known = self
            .branch
            .borrow()
            .as_ref()
            .filter(|(folder, _)| *folder == cwd)
            .and_then(|(_, branch)| branch.clone());
        let (folder, branch) = super::chips::texts(&cwd, &ide_core::home(), known);
        if let Some(field) = self.input() {
            field.show_context(&folder, branch.as_deref());
        }
        if self.asking.replace(true) {
            return;
        }
        let id = view.id();
        let asked = cwd.clone();
        crate::git::branch_soon(&cwd, move |branch| {
            if let Some(view) = crate::find(id) {
                view.ivars().field.branch_read(&view, asked, branch);
            }
        });
    }

    /// The branch of `folder` came: the chips show it if it changed while the shell is still there.
    fn branch_read(&self, view: &TerminalView, folder: PathBuf, branch: Option<String>) {
        self.asking.set(false);
        let read = Some((folder, branch));
        if *self.branch.borrow() == read {
            return;
        }
        *self.branch.borrow_mut() = read;
        if self.shown() {
            self.show_context(view);
        }
    }

    /// A program entered or left the alternate screen since the field last looked: the field and its icon step aside
    /// or come back; the marks of OSC 133 do not tell.
    pub(crate) fn follow_screen(&self, view: &TerminalView) {
        let Some(was) = self.try_state(|state| state.full_screen) else {
            return;
        };
        let now = view
            .with_session(|session| session.input_modes().alternate_screen)
            .unwrap_or(false);
        if now != was {
            self.update(view);
        }
    }

    /// Whether the field shows now.
    pub(crate) fn shown(&self) -> bool {
        self.input().is_some_and(InputField::is_visible)
    }

    /// The field's text changed. The history's suggestion for it shows in grey (E8): the rest of a command that starts
    /// with what was typed, or with nothing typed the command most likely next.
    pub(crate) fn text_changed(&self, view: &TerminalView) {
        let Some(field) = self.input() else { return };
        field.fit();
        let text = field.text();
        self.suggest(view, field, &text);
        self.colour(view, field, &text);
        let menu = &view.ivars().menu;
        if !menu.raw_is_open() {
            menu.follow(view, &text);
        }
    }

    /// →, ⌃F or ⌃E: takes the suggestion; whether there was one.
    pub(crate) fn accept(&self, view: &TerminalView) -> bool {
        let Some(line) = self.suggestion.borrow().clone() else {
            return false;
        };
        view.ivars().menu.close_quietly();
        if let Some(field) = self.input() {
            field.set_text(&line);
        }
        true
    }

    /// Tab: takes the suggestion where it is the one line meant; whether it did, else Tab opens the menu.
    pub(crate) fn tab_accept(&self, view: &TerminalView) -> bool {
        self.sure.get() && self.accept(view)
    }

    /// ⌃→: takes the suggestion's next word; whether there was one.
    pub(crate) fn accept_word(&self, view: &TerminalView) -> bool {
        let Some(line) = self.suggestion.borrow().clone() else {
            return false;
        };
        let Some(field) = self.input() else {
            return false;
        };
        let text = field.text();
        let Some(rest) = line.strip_prefix(text.as_str()) else {
            return false;
        };
        let spaces = rest.len() - rest.trim_start().len();
        let word = rest[spaces..].find(char::is_whitespace).unwrap_or(rest.len() - spaces);
        let taken = format!("{text}{}", &rest[..spaces + word]);
        view.ivars().menu.close_quietly();
        field.set_text(&taken);
        true
    }

    /// Return: what the field holds goes to the shell as one paste and a carriage return.
    pub(crate) fn submit(&self, view: &TerminalView) {
        let bracketed = view
            .with_session(|session| session.input_modes().bracketed_paste)
            .unwrap_or(false);
        view.ivars().menu.close_quietly();
        let Some(field) = self.input() else {
            return;
        };
        let text = field.text();
        let bytes = self.with_state(|state| state.submit(&text, bracketed));
        field.set_text("");
        view.with_session(|session| session.type_bytes(bytes));
        let id = view.id();
        ide_ui_common::util::main_after(CONTINUATION_WAIT, move || {
            if let Some(view) = crate::find(id) {
                let field = &view.ivars().field;
                field.with_state(Field::continuation_timed_out);
                field.update(&view);
            }
        });
    }

    /// ↑ (`older`) and ↓ step through the field's history.
    pub(crate) fn history(&self, older: bool) {
        let Some(field) = self.input() else { return };
        let entry = if older {
            let text = field.text();
            self.with_state(|state| state.older(&text))
        } else {
            self.with_state(Field::newer)
        };
        if let Some(entry) = entry {
            field.set_text(&entry);
        }
    }

    /// ⌃R: the newest earlier entry holding what the field holds.
    pub(crate) fn search(&self) {
        let Some(field) = self.input() else { return };
        let text = field.text();
        match self.with_state(|state| state.search(&text)) {
            Some(entry) => field.set_text(&entry),
            None => objc2_app_kit::NSBeep(),
        }
    }

    /// Hands the keyboard on to the field while it shows, however the terminal got it: a click once its button is up,
    /// a tab switch, the window coming to the front.
    pub(crate) fn pass_keys(&self, view: &TerminalView) {
        if !self.shown() || view.in_copy_mode() {
            return;
        }
        let id = view.id();
        ide_ui_common::util::main_soon(move || {
            let Some(view) = crate::find(id).filter(|view| !view.in_copy_mode() && !view.ivars().mouse.held()) else {
                return;
            };
            let part = &view.ivars().field;
            if part.with_state(|state| state.visible())
                && let Some(field) = part.input()
            {
                field.set_visible(true, Focus::Take);
            }
        });
    }

    /// Escape: the keyboard goes to the terminal for raw typing until the next prompt (F99).
    pub(crate) fn leave(&self, view: &TerminalView) {
        self.with_state(|state| state.raw = true);
        self.update(view);
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
    }

    /// The field takes up the terminal's face, size and colours.
    pub(crate) fn style(&self, view: &TerminalView) {
        let theme = view.ivars().appearance.theme().clone();
        if let Some(field) = self.input() {
            field.style(&Self::font(view), &theme);
        }
        self.text_changed(view);
    }

    /// The font of the field and of the completion menu, which also opens at the prompt of a session whose field was
    /// never built.
    pub(crate) fn font(view: &TerminalView) -> Retained<NSFont> {
        let size = view.font_size();
        let family = crate::host().config().face().family;
        (!family.is_empty() && family != "SF Mono")
            .then(|| NSFont::fontWithName_size(&ide_ui_common::util::ns(&family), size))
            .flatten()
            .unwrap_or_else(|| NSFont::monospacedSystemFontOfSize_weight(size, 0.0))
    }
}

impl TerminalView {
    /// What the chips above the field say, folder first.
    pub fn field_context(&self) -> Vec<String> {
        self.ivars().field.input().map(InputField::context).unwrap_or_default()
    }

    /// Turns the field of this session on or off (F209).
    pub fn toggle_field(&self) {
        let field = &self.ivars().field;
        field.with_state(|state| state.enabled = !state.enabled);
        field.update(self);
    }

    /// Turns the field of this session on or off, as a session stored with it on or off comes back.
    pub fn set_field_enabled(&self, on: bool) {
        let field = &self.ivars().field;
        field.with_state(|state| state.enabled = on);
        field.update(self);
    }

    pub fn field_shown(&self) -> bool {
        self.ivars().field.shown()
    }

    /// The field's text and what shows faint beside it: the suggestion after the text, else the hint at the right.
    pub fn field_contents(&self) -> (String, String) {
        self.ivars()
            .field
            .input()
            .map(|field| {
                let ghost = field.ghost();
                (field.text(), if ghost.is_empty() { field.hint() } else { ghost })
            })
            .unwrap_or_default()
    }

    /// Puts `text` into the field without sending it, as typing it would.
    pub fn type_into_field(&self, text: &str) {
        if let Some(field) = self.ivars().field.input() {
            field.set_text(text);
        }
    }

    pub fn field_enabled(&self) -> bool {
        self.ivars().field.with_state(|state| state.enabled)
    }

    /// Puts `text` into the field and sends it, as typing it and Return would; nothing while the field is away.
    pub fn submit_command(&self, text: &str) -> bool {
        let part = &self.ivars().field;
        let Some(field) = part.input().filter(|field| field.is_visible()) else {
            return false;
        };
        field.set_text(text);
        part.submit(self);
        true
    }
}
