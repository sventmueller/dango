//! Vim on a text that takes no changes: motions, yanks, searches and macros run as ever, and what would change the text
//! says so and leaves the copy, the registers and Normal mode as they are, as the editor's text would refuse it.

use modalkit::actions::{Action, EditAction, EditorAction, HistoryAction};
use modalkit::editing::application::EmptyInfo;
use modalkit::editing::context::{EditContext, Resolve};
use modalkit::editing::cursor::{Cursor, CursorGroup, CursorState};
use modalkit::keybindings::BindingMachine;

use crate::{Before, Effect, Mode, Note, Outcome, Vim};

impl Vim {
    /// Whether the text takes no changes, which the editor says before the keys.
    pub fn set_read_only(&mut self, read_only: bool) {
        self.read_only = read_only;
    }

    /// Whether a text that takes no changes refuses `action`, which takes note of it.
    pub(crate) fn refuses(&mut self, action: &Action<EmptyInfo>, context: &EditContext) -> bool {
        let refused = self.read_only && changes_text(action, context);
        self.refused |= refused;
        refused
    }

    /// Whether the key since `before` did what a read-only text refuses: a refused change, one of the copy after all,
    /// or a mode that types.
    pub(crate) fn was_refused(&mut self, before: &Before, changes: bool) -> bool {
        let refused = std::mem::take(&mut self.refused);
        self.read_only
            && (refused
                || matches!(self.mode(), Mode::Insert | Mode::Replace)
                || changes && before.text != *self.buffer.get())
    }

    /// Goes back to the copy `before` the refused key, in Normal mode, and says that the text takes no changes.
    pub(crate) fn refuse(&mut self, before: Before, mut effects: Vec<Effect>) -> Outcome {
        self.keys.reset_mode();
        self.pending.clear();
        if before.text != *self.buffer.get() {
            self.buffer.set_text(before.text);
        }
        self.added_break = before.added_break;
        let (line, column) = before.cursor;
        let last = self.buffer.get_columns(line).saturating_sub(1);
        let cursor = CursorState::Location(Cursor::new(line, column.min(last)));
        self.buffer.set_group(self.group, CursorGroup::new(cursor, Vec::new()));
        effects.push(Effect::Note(Note::ReadOnly));
        Outcome {
            replacements: Vec::new(),
            effects,
        }
    }
}

fn changes_text(action: &Action<EmptyInfo>, context: &EditContext) -> bool {
    match action {
        Action::Editor(EditorAction::Edit(edit, _)) => {
            !matches!(context.resolve(edit), EditAction::Motion | EditAction::Yank(..))
        }
        Action::Editor(EditorAction::History(history)) => !matches!(history, HistoryAction::Checkpoint),
        Action::Editor(EditorAction::InsertText(_) | EditorAction::Complete(..)) => true,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEXT: &str = "one 1 two\nthree\nfour";

    fn read_only() -> Vim {
        let mut vim = Vim::new(TEXT);
        vim.set_read_only(true);
        vim.keys("w");
        vim
    }

    #[test]
    fn whatever_changes_the_text_is_refused_once_and_leaves_the_copy_and_normal_mode() {
        let changes = [
            "dd",
            "x",
            "D",
            "J",
            "~",
            "p",
            "rx",
            "<C-A>",
            "<C-X>",
            "i",
            "a",
            "o",
            "O",
            "R",
            "A",
            "cw",
            "cc",
            "S",
            ">>",
            "<<",
            "==",
            ":s/o/x/<Enter>",
            "u",
            "<C-R>",
            "vd",
            "Vjd",
            "<C-V>jIx<Esc>",
            "g~~",
        ];
        for keys in changes {
            let mut vim = read_only();
            let done = vim.keys(keys);
            assert_eq!(done.replacements, [], "{keys}");
            assert_eq!(vim.text(), TEXT, "{keys}");
            assert_eq!(vim.mode(), Mode::Normal, "{keys}");
            let notes = done.effects.iter().filter(|e| **e == Effect::Note(Note::ReadOnly));
            assert!(notes.count() >= 1, "{keys}: {:?}", done.effects);
            assert!(
                !done.effects.iter().any(|e| matches!(
                    e,
                    Effect::Undo(_) | Effect::Redo(_) | Effect::Indent(..) | Effect::Reindent(_)
                )),
                "{keys}: {:?}",
                done.effects
            );
            vim.set_read_only(false);
            assert_eq!(vim.keys("x").replacements.len(), 1, "{keys}: the next key acts as ever");
        }
    }

    #[test]
    fn motions_yanks_visual_mode_and_searches_go_on_and_a_refused_delete_keeps_the_register() {
        let mut vim = read_only();
        assert_eq!(vim.cursor(), (0, 4));
        assert_eq!(vim.keys("yy").effects, []);
        vim.keys("jdd");
        assert_eq!(vim.cursor(), (1, 4));
        assert_eq!(vim.store.registers.unnamed_text(), "one 1 two\n");
        vim.keys("ggv$");
        assert_eq!(vim.mode(), Mode::Visual);
        vim.keys("<Esc>");
        vim.keys("/four<Enter>");
        assert_eq!(vim.cursor(), (2, 0));
    }

    #[test]
    fn repeating_a_change_and_taking_the_line_back_are_refused_once_the_text_is_read_only() {
        let mut vim = Vim::new(TEXT);
        vim.keys("x");
        let text = vim.text();
        vim.set_read_only(true);
        for keys in [".", "U"] {
            let done = vim.keys(keys);
            assert_eq!(done.replacements, [], "{keys}");
            assert_eq!(done.effects, [Effect::Note(Note::ReadOnly)], "{keys}");
            assert_eq!(vim.text(), text, "{keys}");
        }
    }
}
