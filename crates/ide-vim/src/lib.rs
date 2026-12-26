//! Vim's modes, keys, motions and operators (E104–E106) without AppKit: the only crate that knows `modalkit`. A
//! [`Vim`] holds a shadow copy of an editor's text with LF line ends only, feeds keys to `modalkit`'s Vim machine,
//! lets its `EditBuffer` carry out operators, registers, marks, visual mode and macros on the copy, and hands back what
//! changed as replacements by line and column in characters, which the editor applies to its own text. Undo and redo
//! go to the editor's own history, and `/`, `?`, `n` and `N` search with Rust's regular expressions.
//!
//! ```
//! use ide_vim::{Mode, Vim};
//!
//! let mut vim = Vim::new("one two\nthree\n");
//! vim.keys("w");
//! assert_eq!(vim.cursor(), (0, 4));
//! let done = vim.keys("dd");
//! assert_eq!(vim.text(), "three\n");
//! assert_eq!(done.replacements.len(), 1);
//! vim.keys("i");
//! assert_eq!(vim.mode(), Mode::Insert);
//! ```

#![forbid(unsafe_code)]

mod diff;
mod note;
mod objects;
mod outcome;
mod read_only;
mod restore;
mod search;

use std::str::FromStr;
use std::sync::Arc;

use modalkit::actions::{
    Action, CommandBarAction, EditAction, Editable, EditorAction, HistoryAction, Jumpable, SelectionAction,
};
use modalkit::editing::application::EmptyInfo;
use modalkit::editing::buffer::{CursorGroupId, EditBuffer};
use modalkit::editing::context::{EditContext, Resolve};
use modalkit::editing::cursor::{Cursor, CursorGroup, CursorState};
use modalkit::editing::key::KeyManager;
use modalkit::editing::objects::host_object;
use modalkit::editing::rope::EditRope;
use modalkit::editing::store::Store;
use modalkit::env::vim::keybindings::default_vim_keys;
use modalkit::key::TerminalKey;
use modalkit::keybindings::BindingMachine;
use modalkit::prelude::{
    Case, EditTarget, IndentChange, MoveDir1D, MoveDirMod, MoveType, RangeType, RepeatType, SearchType,
    SelectionResizeStyle, Specifier, TargetShape, ViewportContext,
};

pub use note::Note;
pub use objects::{Object, ObjectKind, Place};
pub use outcome::{Effect, Mode, Outcome, Replacement};
use search::{Found, Search, Step};

/// The copy as it was before a key.
struct Before {
    text: EditRope,
    added_break: bool,
    cursor: (usize, usize),
}

pub struct Vim {
    keys: KeyManager<TerminalKey, Action<EmptyInfo>, RepeatType>,
    buffer: EditBuffer<EmptyInfo>,
    store: Store<EmptyInfo>,
    group: CursorGroupId,
    viewport: ViewportContext<Cursor>,
    search: Search,
    /// Whether the unnamed register is the system clipboard too (`vimClipboard`).
    shared_clipboard: bool,
    /// The copy ends with a line break that the editor's text lacks: `modalkit` needs one there and reads it as the
    /// end of the last line, as Vim does.
    added_break: bool,
    /// The keys the machine took since it last acted, such as `d` or `"a` while their command waits for more.
    pending: Vec<String>,
    /// The selection Visual mode had last and the mode, for `gv`.
    last_selection: Option<(CursorState, Mode)>,
    /// The line the latest changes went to and its text before the first of them, for `U`.
    line_undo: Option<(usize, String)>,
    /// The objects of the syntax for `af`, `ac` and `a/`.
    finder: objects::Finder,
    /// The text takes no changes.
    read_only: bool,
    /// The key fed now would have changed a text that takes no changes.
    refused: bool,
    /// The key fed now ran `~`, typed or repeated.
    toggled: bool,
}

impl Vim {
    /// Vim on a copy of `text`, in Normal mode at its start.
    pub fn new(text: &str) -> Vim {
        let (copy, added_break) = shadow(text);
        let mut buffer = EditBuffer::from_str(String::from("editor"), &copy);
        let group = buffer.create_group();
        buffer.set_host_objects(Some(Arc::new(objects::Finder::default())));
        Vim {
            keys: KeyManager::new(default_vim_keys::<EmptyInfo>()),
            buffer,
            store: Store::default(),
            group,
            viewport: ViewportContext::default(),
            search: Search::default(),
            shared_clipboard: false,
            added_break,
            pending: Vec::new(),
            last_selection: None,
            line_undo: None,
            finder: objects::Finder::default(),
            read_only: false,
            refused: false,
            toggled: false,
        }
    }

    /// Takes the objects of the syntax that the editor found in its text as it is now, for `af`, `ac`, `a/` and their
    /// inner forms; they move along with the text's changes until the next ones come.
    pub fn set_objects(&mut self, objects: Vec<Object>) {
        self.finder = objects::Finder::new(objects);
        self.buffer.set_host_objects(Some(Arc::new(self.finder.clone())));
    }

    /// The text changed by `edit`, which the objects of the syntax follow.
    fn move_objects(&mut self, edit: &Replacement) {
        self.finder.edited(edit);
        self.buffer.set_host_objects(Some(Arc::new(self.finder.clone())));
    }

    /// Makes the unnamed register the system clipboard too, or Vim's own again.
    pub fn share_clipboard(&mut self, shared: bool) {
        self.shared_clipboard = shared;
    }

    /// Takes the system clipboard's `text` into `"+` and `"*`, and into the unnamed register while it is shared;
    /// the editor calls it before a key that may paste. Text that ends with a line break pastes as whole lines.
    pub fn set_clipboard(&mut self, text: &str) {
        let text = text.replace("\r\n", "\n");
        self.store.registers.set_system_text(&text);
        if self.shared_clipboard && self.store.registers.unnamed_text() != text {
            self.store.registers.set_unnamed_text(&text);
        }
    }

    /// Takes `text` as the editor's text again after a change Vim did not make, such as the agent's or the file's,
    /// keeping the cursor where it was as far as the text reaches; where the first change begins, if any.
    pub fn resync(&mut self, text: &str) -> Option<(usize, usize)> {
        let (copy, added_break) = shadow(text);
        self.take_copy(copy.into(), added_break)
    }

    /// [`Vim::resync`] from the editor's rope, whose leaves the copy shares unless the text holds a CRLF.
    pub fn resync_rope(&mut self, text: &ropey::Rope) -> Option<(usize, usize)> {
        let (copy, added_break) = shadow_rope(text);
        self.take_copy(copy.into(), added_break)
    }

    fn take_copy(&mut self, copy: EditRope, added_break: bool) -> Option<(usize, usize)> {
        let cursor = self.cursor();
        let before = visible(self.buffer.get().as_rope(), self.added_break);
        self.added_break = added_break;
        self.buffer.set_text(copy);
        self.set_cursor(cursor.0, cursor.1);
        let after = visible(self.buffer.get().as_rope(), self.added_break);
        let change = diff::difference(&before, &after)?;
        self.move_objects(&change);
        self.note_line_change(&before, &change);
        Some(change.start)
    }

    /// The editor's text as Vim's copy has it, with LF line ends.
    pub fn text(&self) -> String {
        visible(self.buffer.get().as_rope(), self.added_break).to_string()
    }

    /// The cursor as a line and a column in characters, counted from 0.
    pub fn cursor(&mut self) -> (usize, usize) {
        let cursor = self.buffer.get_leader(self.group);
        (cursor.y, cursor.x)
    }

    /// Puts the cursor at `line` and `column`, as a click or the editor's own move does.
    pub fn set_cursor(&mut self, line: usize, column: usize) {
        let lines = self.buffer.get_lines().max(1);
        let line = line.min(lines - 1);
        let column = column.min(self.buffer.get_columns(line));
        self.buffer.set_leader(self.group, Cursor::new(line, column));
    }

    /// How many places typing goes to: more than one while Insert mode goes on from `I` or `A` in Visual block mode,
    /// which the editor's own typing would put in one line only.
    pub fn carets(&self) -> usize {
        1 + self.buffer.get_followers(self.group).len()
    }

    pub fn mode(&self) -> Mode {
        if self.search.is_open() {
            return Mode::Prompt;
        }
        mode_of(self.keys.show_mode().as_deref())
    }

    /// Feeds the character `c` as typed, `<` and spaces included, which [`Vim::keys`] would read as key names.
    pub fn char(&mut self, c: char) -> Outcome {
        use modalkit::key::event::{KeyCode, KeyEvent, KeyModifiers};
        self.key(TerminalKey::from(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE)))
    }

    /// The selection of Visual mode as its first and last character, each a line and a column; `None` outside it.
    pub fn selection(&mut self) -> Option<((usize, usize), (usize, usize))> {
        if !matches!(self.mode(), Mode::Visual | Mode::VisualLine | Mode::VisualBlock) {
            return None;
        }
        let (a, b, _) = self.buffer.get_leader_selection(self.group)?;
        let (first, last) = if (a.y, a.x) <= (b.y, b.x) { (a, b) } else { (b, a) };
        Some(((first.y, first.x), (last.y, last.x)))
    }

    /// What the prompt after `/`, `?` or `:` shows while it is open.
    pub fn prompt(&self) -> Option<String> {
        self.search.shown()
    }

    /// Feeds the keys written as Vim writes them, such as `dd`, `ciw<Esc>` or `<C-R>`, and says what they did.
    pub fn keys(&mut self, keys: &str) -> Outcome {
        let mut outcome = Outcome::default();
        for key in parse(keys) {
            let one = self.key(key);
            outcome.replacements.extend(one.replacements);
            outcome.effects.extend(one.effects);
        }
        outcome
    }

    pub(crate) fn key(&mut self, key: TerminalKey) -> Outcome {
        let name = key.to_string();
        let normal = self.mode() == Mode::Normal;
        let idle = normal && self.pending.is_empty();
        // A clone of the rope shares its nodes; it becomes text only when an action may have changed it.
        let before = Before {
            text: self.buffer.get().clone(),
            added_break: self.added_break,
            cursor: self.cursor(),
        };
        let unnamed = self.store.registers.unnamed_text();
        let mut effects = Vec::new();
        let mut undo_line = false;
        self.toggled = false;
        let changes = if self.search.is_open() {
            self.prompt_key(&key, &mut effects)
        } else if idle && matches!(name.as_str(), "/" | "?" | ":") {
            // Opened here rather than by the machine, which would record the key in a macro without the pattern.
            self.search.open(name.chars().next().unwrap_or(':'));
            false
        } else if idle && name == "U" {
            undo_line = true;
            self.refused = self.read_only;
            !self.read_only && self.undo_line()
        } else if normal && self.is_reselect(&name) {
            self.reselect(&mut effects);
            false
        } else {
            self.feed(key, &mut effects)
        };
        if let Some(copied) = self.store.registers.take_system_written() {
            effects.push(Effect::Copy(copied));
        } else if self.shared_clipboard {
            let now = self.store.registers.unnamed_text();
            if now != unnamed {
                effects.push(Effect::Copy(now));
            }
        }
        if self.was_refused(&before, changes) {
            return self.refuse(before, effects);
        }
        let replacement = if changes {
            self.changed_since(&before.text, before.added_break, !undo_line)
        } else {
            None
        };
        if let Some(replacement) = &replacement {
            self.move_objects(replacement);
        }
        if normal && self.mode() == Mode::Normal {
            self.settle_cursor(&name, replacement.as_ref());
        }
        self.remember_selection();
        Outcome {
            replacements: replacement.into_iter().collect(),
            effects,
        }
    }

    /// Feeds `key` to `modalkit`'s machine and carries out what it does; whether that may have changed the text.
    fn feed(&mut self, key: TerminalKey, effects: &mut Vec<Effect>) -> bool {
        let name = key.to_string();
        self.pending.push(name.clone());
        self.keys.input_key(key);
        let (mut changes, mut acted) = (false, false);
        while let Some((action, context)) = self.keys.pop() {
            acted = true;
            changes |= may_change_text(&action, &context);
            effects.extend(self.act(&action, &context));
        }
        if acted || name == "<Esc>" {
            self.pending.clear();
        }
        changes
    }

    /// The replacement that turns the editor's text of `before`, a state of the copy that ended in a line break of
    /// its own with `before_break`, into the one of the copy now; with `line`, `U` takes note of it.
    fn changed_since(&mut self, before: &EditRope, before_break: bool, line: bool) -> Option<Replacement> {
        let old = visible(before.as_rope(), before_break);
        let new = visible(self.buffer.get().as_rope(), self.added_break);
        let copy = self.buffer.get().as_rope();
        if copy.len_chars() == 0 || copy.char(copy.len_chars() - 1) != '\n' {
            // `modalkit` reads its text as ending in a line break; one it adds is not the editor's.
            self.buffer.append_text("");
            self.added_break = true;
        }
        let replacement = diff::difference(&old, &new)?;
        if line {
            self.note_line_change(&old, &replacement);
        }
        Some(replacement)
    }

    /// Puts the cursor where Vim leaves it after `key` in Normal mode, where `modalkit` leaves it elsewhere: on the
    /// last character typed after `.` repeated an insertion.
    fn settle_cursor(&mut self, key: &str, replacement: Option<&Replacement>) {
        if let (".", Some(replaced), false) = (key, replacement, self.toggled)
            && !replaced.text.is_empty()
            && !replaced.text.contains('\n')
        {
            let end = replaced.start.1 + replaced.text.chars().count();
            self.set_cursor(replaced.start.0, end.saturating_sub(1));
        }
    }

    /// Moves the cursor one further after `~`, as Vim does whether or not the character has another case.
    fn pass_toggled(&mut self) {
        self.toggled = true;
        let (line, column) = self.cursor();
        let last = self.buffer.get_columns(line).saturating_sub(1);
        self.set_cursor(line, (column + 1).min(last));
    }

    /// Carries out one action of the machine on the copy, or says what the editor does for it.
    fn act(&mut self, action: &Action<EmptyInfo>, context: &EditContext) -> Vec<Effect> {
        if self.refuses(action, context) {
            return Vec::new();
        }
        let ctx = (self.group, &self.viewport, context);
        match action {
            Action::NoOp => Vec::new(),
            Action::Editor(EditorAction::History(HistoryAction::Undo(count))) => {
                vec![Effect::Undo(context.resolve(count))]
            }
            Action::Editor(EditorAction::History(HistoryAction::Redo(count))) => {
                vec![Effect::Redo(context.resolve(count))]
            }
            // Undo is the editor's; `modalkit`'s own history keeps a copy of the text per checkpoint, which costs half
            // a second in a 10 MB file.
            Action::Editor(EditorAction::History(HistoryAction::Checkpoint)) => Vec::new(),
            Action::Editor(EditorAction::Edit(edit, target))
                if matches!(context.resolve(edit), EditAction::Indent(_)) =>
            {
                self.indent(context.resolve(edit), target, context)
            }
            Action::CommandBar(_) | Action::Search(..) => self.search_action(action, context),
            Action::Editor(EditorAction::Edit(_, EditTarget::Search(kind, ..)))
                if !matches!(kind, SearchType::Char(_)) =>
            {
                self.search_action(action, context)
            }
            Action::Editor(editor) => match self.buffer.editor_command(editor, &ctx, &mut self.store) {
                Ok(_) => {
                    if is_tilde(editor) {
                        self.pass_toggled();
                    }
                    Vec::new()
                }
                Err(error) => vec![Effect::Note(Note::of_edit(&error))],
            },
            Action::Macro(act) => match self.keys.macro_command(act, context, &mut self.store) {
                Ok(_) => Vec::new(),
                Err(error) => vec![Effect::Note(Note::of_edit(&error))],
            },
            Action::Repeat(kind) => {
                self.keys.repeat(kind.clone(), Some(context.clone()));
                Vec::new()
            }
            Action::Jump(list, dir, count) => match self.buffer.jump(*list, *dir, context.resolve(count), &ctx) {
                Ok(_) => Vec::new(),
                Err(error) => vec![Effect::Note(Note::of_ui(&error))],
            },
            _ => Vec::new(),
        }
    }

    /// The prompt after `/`, `?` and `:`, and `n`, `N`, `*` and `#`, which search with Rust's regular expressions
    /// here; after an operator, such as `dn`, they are not supported.
    fn search_action(&mut self, action: &Action<EmptyInfo>, context: &EditContext) -> Vec<Effect> {
        let operation: EditAction = context.resolve(&Specifier::Contextual);
        let motion = matches!(operation, EditAction::Motion);
        match action {
            Action::CommandBar(CommandBarAction::Focus(prompt, ..)) => {
                // The prompt is this crate's own; the machine would wait in its command mode.
                self.keys.reset_mode();
                if !motion {
                    return vec![self.unsupported()];
                }
                self.search.open(prompt.chars().next().unwrap_or(':'));
                Vec::new()
            }
            Action::Search(flip, count) => self.search_again(flip, context.resolve(count)),
            Action::Editor(EditorAction::Edit(_, EditTarget::Search(kind, flip, count))) => {
                if !motion {
                    return vec![self.unsupported()];
                }
                let count = context.resolve(count);
                let SearchType::Word(_, whole) = kind else {
                    return self.search_again(flip, count);
                };
                let (cursor, text) = (self.cursor(), self.buffer.get_text());
                let forward = context.get_search_regex_dir() == MoveDir1D::Next;
                let found = self.search.word(forward, *whole, count, &text, cursor);
                self.jump(found)
            }
            _ => Vec::new(),
        }
    }

    /// `n` or `N` `count` times.
    fn search_again(&mut self, flip: &MoveDirMod, count: usize) -> Vec<Effect> {
        let (cursor, text) = (self.cursor(), self.buffer.get_text());
        let found = self
            .search
            .again(matches!(flip, MoveDirMod::Flip), count, &text, cursor);
        self.jump(found)
    }

    /// Moves the cursor to the match a search `found` and marks it, or says why there is none.
    fn jump(&mut self, found: Result<Found, Note>) -> Vec<Effect> {
        match found {
            Ok(found) => {
                self.set_cursor(found.start.0, found.start.1);
                vec![Effect::Highlight(Some((found.start, found.end)))]
            }
            Err(note) => vec![Effect::Note(note)],
        }
    }

    /// The keys of a command the Vim mode does not support, as typed.
    fn unsupported(&self) -> Effect {
        Effect::Note(Note::UnsupportedCommand(self.pending.concat()))
    }

    /// A key typed into the prompt; whether an Ex command it ran may have changed the text.
    fn prompt_key(&mut self, key: &TerminalKey, effects: &mut Vec<Effect>) -> bool {
        let cursor = self.cursor();
        let buffer = &self.buffer;
        match self.search.key(key, || buffer.get_text(), cursor) {
            Step::Typing => false,
            Step::Jump(found) => {
                effects.extend(self.jump(Ok(found)));
                false
            }
            Step::Command(command) => {
                effects.extend(self.ex(&command));
                true
            }
            Step::Failed(note) => {
                effects.push(Effect::Note(note));
                false
            }
        }
    }

    /// `>`, `<` and `=` with `target`: the lines they reach go to the editor, which knows its indentation.
    fn indent(&mut self, edit: EditAction, target: &EditTarget, context: &EditContext) -> Vec<Effect> {
        let EditAction::Indent(change) = edit else {
            return Vec::new();
        };
        let Some(lines) = self.indented_lines(target, context) else {
            return Vec::new();
        };
        match change {
            IndentChange::Increase(count) => vec![Effect::Indent(lines, context.resolve(&count).cast_signed())],
            IndentChange::Decrease(count) => vec![Effect::Indent(lines, -context.resolve(&count).cast_signed())],
            IndentChange::Auto => vec![Effect::Reindent(lines)],
        }
    }

    /// The lines an indent with `target` reaches: the selection's in Visual mode, the lines a motion passes over, those
    /// of a text object, or the count of lines from the cursor's; none without such an object around the cursor.
    fn indented_lines(&mut self, target: &EditTarget, context: &EditContext) -> Option<std::ops::Range<usize>> {
        let line = self.cursor().0;
        if let Some(selection) = self.buffer.get_leader_selection(self.group) {
            let (a, b, _) = selection;
            let (first, last) = (a.y.min(b.y), a.y.max(b.y));
            self.buffer.set_leader(self.group, Cursor::new(first, 0));
            return Some(first..last + 1);
        }
        let reached = match target {
            EditTarget::Range(range, inner, count) if *range != RangeType::Line => {
                let lines = match range {
                    RangeType::Paragraph => self.paragraph_lines(line, context.resolve(count), !inner)?,
                    _ => self.object_lines(target, context)?,
                };
                self.buffer.set_leader(self.group, Cursor::new(lines.start, 0));
                return Some(lines);
            }
            EditTarget::Motion(..) => {
                let cursor = self.buffer.get_leader(self.group);
                let motion = EditorAction::Edit(Specifier::Exact(EditAction::Motion), target.clone());
                let ctx = (self.group, &self.viewport, context);
                let moved = self.buffer.editor_command(&motion, &ctx, &mut self.store).is_ok();
                let reached = if moved { self.cursor().0 } else { line };
                self.buffer.set_leader(self.group, cursor);
                reached
            }
            EditTarget::Range(_, _, count) => line + context.resolve(count).saturating_sub(1),
            _ => line,
        };
        let last = reached.max(line).min(self.buffer.get_lines().saturating_sub(1));
        let first = reached.min(line);
        self.buffer.set_leader(self.group, Cursor::new(first, 0));
        Some(first..last + 1)
    }

    /// The lines of the paragraph, or of the blank lines, around `line` and as many more in turn as `count` asks for, as
    /// `modalkit` finds no paragraphs. `around` takes the blank lines after each paragraph along, or those before it at
    /// the end of the text; none for blank lines no paragraph follows.
    fn paragraph_lines(&self, line: usize, count: usize, around: bool) -> Option<std::ops::Range<usize>> {
        let (text, lines) = (self.buffer.get(), self.buffer.get_lines());
        let alike = |a: usize, b: usize| text.is_blank_line(a) == text.is_blank_line(b);
        let start_of = |line: usize| (0..line).rev().take_while(|&l| alike(l, line)).last().unwrap_or(line);
        let mut first = start_of(line);
        let mut end = line;
        let blocks = count.max(1).saturating_mul(if around { 2 } else { 1 });
        let mut taken = 0;
        while taken < blocks && end < lines {
            let begun = end;
            while end < lines && alike(end, begun) {
                end += 1;
            }
            taken += 1;
        }
        if around && taken % 2 == 1 {
            if text.is_blank_line(line) {
                return None;
            }
            if first > 0 {
                first = start_of(first - 1);
            }
        }
        Some(first..end.max(line + 1))
    }

    /// The lines of the text object `target` around the cursor; the inside of brackets leaves out the lines that hold
    /// nothing but them, as in Vim.
    fn object_lines(&mut self, target: &EditTarget, context: &EditContext) -> Option<std::ops::Range<usize>> {
        if let EditTarget::Range(range @ RangeType::Bracketed(..), false, count) = target
            && host_object(range).is_none()
        {
            let around = EditTarget::Range(range.clone(), true, count.clone());
            let (open, close) = self.object_ends(&around, context)?;
            let (mut first, mut end) = (open.y, close.y + 1);
            if open.y < close.y {
                let text = self.buffer.get().as_rope();
                if text.line(open.y).chars().skip(open.x + 1).all(char::is_whitespace) {
                    first += 1;
                }
                if text.line(close.y).chars().take(close.x).all(char::is_whitespace) {
                    end -= 1;
                }
            }
            return (first < end).then_some(first..end);
        }
        let (start, end) = self.object_ends(target, context)?;
        Some(start.y.min(end.y)..start.y.max(end.y) + 1)
    }

    /// The first and last character of the text object `target` around the cursor, which stays where it is.
    fn object_ends(&mut self, target: &EditTarget, context: &EditContext) -> Option<(Cursor, Cursor)> {
        let before = self.buffer.get_leader_state(self.group).clone();
        let cursor = before.cursor().clone();
        // `modalkit` leaves the selection as it was where it finds no object, so an anchor no text has tells.
        let nowhere = Cursor::new(cursor.y, usize::MAX);
        let unset = CursorState::Selection(cursor, nowhere.clone(), TargetShape::CharWise);
        self.buffer.set_group(self.group, CursorGroup::new(unset, Vec::new()));
        let select = EditorAction::Selection(SelectionAction::Resize(SelectionResizeStyle::Object, target.clone()));
        let ctx = (self.group, &self.viewport, context);
        let selected = self.buffer.editor_command(&select, &ctx, &mut self.store).is_ok();
        let found = self.buffer.get_leader_state(self.group).clone();
        self.buffer.set_group(self.group, CursorGroup::new(before, Vec::new()));
        let start = found.anchor().clone();
        (selected && start != nowhere).then(|| (start, found.cursor().clone()))
    }

    /// The text after the substitution `command`, or why not; `None` for any other command.
    fn substitute(&mut self, command: &str) -> Option<Result<String, Note>> {
        let (text, line) = (self.text(), self.cursor().0);
        self.search.substitute(command, &text, line)
    }

    /// Runs the Ex command `command`, typed after `:`.
    fn ex(&mut self, command: &str) -> Vec<Effect> {
        let command = command.trim();
        match command {
            "w" => vec![Effect::Save],
            "q" => vec![Effect::Close],
            "q!" => vec![Effect::Discard],
            "wq" => vec![Effect::SaveAndClose(true)],
            "x" => vec![Effect::SaveAndClose(false)],
            "noh" | "nohlsearch" => vec![Effect::Highlight(None)],
            line if line.parse::<usize>().is_ok() => {
                let line = line.parse::<usize>().unwrap_or(1).saturating_sub(1);
                self.set_cursor(line, 0);
                Vec::new()
            }
            _ => match self.substitute(command) {
                Some(Ok(text)) => {
                    let cursor = self.cursor();
                    let (copy, added_break) = shadow(&text);
                    self.added_break = added_break;
                    self.buffer.set_text(copy);
                    self.set_cursor(cursor.0, 0);
                    Vec::new()
                }
                Some(Err(note)) => vec![Effect::Note(note)],
                None => vec![Effect::Note(Note::UnsupportedCommand(command.to_string()))],
            },
        }
    }
}

/// Whether `action` is `~`, which toggles the case of the characters from the cursor on.
fn is_tilde(action: &EditorAction) -> bool {
    matches!(
        action,
        EditorAction::Edit(
            Specifier::Exact(EditAction::ChangeCase(Case::Toggle)),
            EditTarget::Motion(MoveType::Column(MoveDir1D::Next, false), _)
        )
    )
}

/// Whether `action` can change the text, so that only those compare the text before and after.
fn may_change_text(action: &Action<EmptyInfo>, context: &EditContext) -> bool {
    match action {
        Action::Editor(EditorAction::Edit(edit, _)) => {
            !matches!(context.resolve(edit), EditAction::Motion | EditAction::Yank(..))
        }
        Action::Editor(EditorAction::InsertText(_) | EditorAction::Selection(_) | EditorAction::Complete(..)) => true,
        Action::Macro(_) | Action::Repeat(_) => true,
        _ => false,
    }
}

/// `text` with LF line ends only, which the copy keeps so that `$` and `x` never reach a CR, and with a line break at
/// its end, which `modalkit` needs; whether that break was added.
fn shadow(text: &str) -> (String, bool) {
    let mut copy = text.replace("\r\n", "\n");
    let added = !copy.ends_with('\n');
    if added {
        copy.push('\n');
    }
    (copy, added)
}

/// Whether `text` holds a CRLF, which the copy keeps as an LF.
pub fn has_crlf(text: &ropey::Rope) -> bool {
    let mut after_cr = false;
    text.chunks().any(|chunk| {
        let found = (after_cr && chunk.starts_with('\n')) || chunk.contains("\r\n");
        after_cr = chunk.ends_with('\r');
        found
    })
}

/// [`shadow`] of a rope: a clone of it, which takes constant time, unless it holds a CRLF.
fn shadow_rope(text: &ropey::Rope) -> (ropey::Rope, bool) {
    if has_crlf(text) {
        let (copy, added) = shadow(&text.to_string());
        return (ropey::Rope::from_str(&copy), added);
    }
    let mut copy = text.clone();
    let len = copy.len_chars();
    let added = len == 0 || copy.char(len - 1) != '\n';
    if added {
        copy.insert_char(len, '\n');
    }
    (copy, added)
}

/// The editor's text of `rope`, a state of the copy: without the line break at its end when the copy `added` it.
fn visible(rope: &ropey::Rope, added: bool) -> ropey::Rope {
    let mut rope = rope.clone();
    let len = rope.len_chars();
    if added && len > 0 && rope.char(len - 1) == '\n' {
        rope.remove(len - 1..);
    }
    rope
}

/// The keys of `keys`, written as Vim writes them: single characters and names in angle brackets such as `<Esc>`.
pub(crate) fn parse(keys: &str) -> Vec<TerminalKey> {
    let mut out = Vec::new();
    let mut rest = keys;
    while let Some(first) = rest.chars().next() {
        if first == '<'
            && let Some(end) = rest.find('>')
            && let Ok(key) = TerminalKey::from_str(&rest[..=end])
        {
            out.push(key);
            rest = &rest[end + 1..];
            continue;
        }
        if let Ok(key) = TerminalKey::from_str(&first.to_string()) {
            out.push(key);
        }
        rest = &rest[first.len_utf8()..];
    }
    out
}

/// The mode a `show_mode` text such as `-- INSERT --` names.
fn mode_of(shown: Option<&str>) -> Mode {
    let shown = shown.unwrap_or_default();
    if shown.contains("VISUAL LINE") {
        Mode::VisualLine
    } else if shown.contains("VISUAL BLOCK") {
        Mode::VisualBlock
    } else if shown.contains("VISUAL") || shown.contains("SELECT") {
        Mode::Visual
    } else if shown.contains("REPLACE") {
        Mode::Replace
    } else if shown.contains("INSERT") {
        Mode::Insert
    } else {
        Mode::Normal
    }
}

#[cfg(test)]
mod editor_tests;
#[cfg(test)]
mod property_tests;
#[cfg(test)]
mod tests;
