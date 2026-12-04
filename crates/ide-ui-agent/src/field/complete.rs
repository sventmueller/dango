//! Completing what the user types in a compose field: what its owner offers, such as slash commands, and `@`
//! mentions of the project's files; and the keys that steer the list.

use dispatch2::MainThreadBound;
use objc2::runtime::Sel;
use objc2::sel;
use objc2_app_kit::NSTextInputClient;
use objc2_foundation::NSRange;

use super::ComposeField;
use crate::mention;
use crate::suggest::{Item, SHOWN};
use ide_ui_common::util::{main_soon, ns};
use ide_ui_common::workspace_host::Workspace;

impl ComposeField {
    /// Offers completions for what is typed at the caret: the owner's, else the mentions and the project's files.
    pub(crate) fn update_suggestions(&self, text: &str) {
        let caret = byte_offset(text, self.text_view.selectedRange().location);
        let hooks = self.hooks();
        if let Some((range, items)) = hooks.as_ref().and_then(|h| h.completions(text, caret)) {
            self.suggestions.ask();
            self.suggestions.show(items, range);
            return;
        }
        let Some((range, query)) = mention::typing(text, caret) else {
            self.suggestions.hide();
            return;
        };
        let special = hooks.map_or_else(Vec::new, |h| h.mention_items(&query.to_lowercase()));
        self.suggestions.show(special.clone(), range.clone());
        let Some(workspace) = self.setup.workspace.filter(|id| Workspace::open(*id).is_some()) else {
            return;
        };
        if query.is_empty() {
            return;
        }
        let asked = self.suggestions.ask();
        let me = MainThreadBound::new(self.me(), self.mtm);
        let answer = move |hits: Vec<crate::Hit>| {
            let files: Vec<(String, String)> = hits
                .into_iter()
                .map(|hit| {
                    let name = hit.path.rsplit('/').next().unwrap_or(&hit.path).to_string();
                    (name, hit.path)
                })
                .collect();
            main_soon(move || {
                let Some(mtm) = objc2::MainThreadMarker::new() else {
                    return;
                };
                let Some(field) = me.get(mtm).upgrade() else { return };
                if !field.suggestions.is_current(asked) {
                    return;
                }
                let mut items = special;
                items.extend(files.into_iter().map(|(name, path)| Item {
                    label: name,
                    insert: mention::written(&path),
                    detail: path,
                    symbol: "doc.text",
                }));
                field.suggestions.show(items, range);
            });
        };
        crate::host::host().query_files(workspace, &query, SHOWN, Box::new(answer));
    }

    /// Return with completions open: takes the chosen one, unless it is typed in full, which only closes the list;
    /// whether it took one.
    pub(crate) fn complete(&self) -> bool {
        let typed_in_full = self
            .suggestions
            .chosen()
            .is_some_and(|(item, range)| self.text().get(range) == Some(item.insert.as_str()));
        if typed_in_full {
            self.suggestions.hide();
            return false;
        }
        self.accept()
    }

    /// Replaces the typed mention with the chosen completion; whether one was open.
    fn accept(&self) -> bool {
        if !self.suggestions.is_shown() {
            return false;
        }
        let Some((item, range)) = self.suggestions.chosen() else {
            self.suggestions.hide();
            return false;
        };
        self.suggestions.hide();
        let text = self.text();
        if range.end > text.len() {
            return true;
        }
        let replaced = utf16_range(&text, range);
        let insert = ns(&format!("{} ", item.insert));
        // SAFETY: The replacement is a string and the range lies inside the text, as `insertText` asks.
        unsafe { self.text_view.insertText_replacementRange(&insert, replaced) };
        true
    }

    /// The completion clicked in the list.
    pub(crate) fn pick(&self, index: usize) {
        self.suggestions.choose(index);
        self.accept();
        self.take_focus();
    }

    /// Commands of the text view: arrows and Tab steer an open completion list, Esc ends a dictation, closes the list
    /// or goes to the owner.
    pub(crate) fn command(&self, command: Sel) -> bool {
        let open = self.suggestions.is_shown();
        if open && command == sel!(moveUp:) {
            self.suggestions.step(-1);
            return true;
        }
        if open && command == sel!(moveDown:) {
            self.suggestions.step(1);
            return true;
        }
        if open && command == sel!(insertTab:) {
            return self.accept();
        }
        // A text view turns Esc into `complete:` unless the key bindings say `cancelOperation:`.
        if command == sel!(cancelOperation:) || command == sel!(complete:) {
            if self.mic.is_some() && crate::host::host().cancel_dictation(&self.text_view) {
                return true;
            }
            if open {
                self.suggestions.hide();
            } else if let Some(hooks) = self.hooks() {
                hooks.escape();
            }
            return true;
        }
        false
    }
}

/// The byte offset in `text` of the UTF-16 offset `units`.
fn byte_offset(text: &str, units: usize) -> usize {
    let mut counted = 0;
    for (at, c) in text.char_indices() {
        if counted >= units {
            return at;
        }
        counted += c.len_utf16();
    }
    text.len()
}

/// The UTF-16 range of the bytes `range` of `text`.
fn utf16_range(text: &str, range: std::ops::Range<usize>) -> NSRange {
    let start = text[..range.start].encode_utf16().count();
    let length = text[range].encode_utf16().count();
    NSRange::new(start, length)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offsets_count_utf16_units_as_text_views_do() {
        let text = "ä @src";
        assert_eq!(byte_offset(text, 2), 3);
        assert_eq!(utf16_range(text, 3..7), NSRange::new(2, 4));
    }
}
