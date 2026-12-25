//! Completion: a list below the cursor that typing filters, while the editor keeps the keyboard; a cursor moved
//! elsewhere closes it. The servers' items come first, then the snippets (E544), but for one typed exactly. Return, Tab
//! or a click inserts the chosen item with its extra edits, such as an import, as one undoable step; a snippet's tab
//! stops are then visited with Tab.

use std::ops::Range;

use ide_document::Change;
use ide_lsp::lsp_types::{CompletionContext, CompletionItem, CompletionTriggerKind};
use ide_lsp::offsets as text;
use ide_snippets::syntax::Snippet;
use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSLineBreakMode, NSPanel, NSScrollView, NSTableColumn, NSTableView, NSTableViewStyle,
    NSTextView, NSView, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSIndexSet, NSPoint, NSRect, NSSize};

use crate::LspState;
use crate::editor::{Editor, state_of};
use crate::held::completion::{Answer, Completion, CompletionList, ListIvars, Origin, Session};
use crate::held::marks::follow;
use crate::host as editor;
use crate::servers::{server_by_id, servers_of};
use crate::snippets;
use crate::state::ViewState;
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::ui_size::scaled;
use ide_ui_common::util::{activate, label, main_soon, ns};
use ide_ui_common::{paint, scale, style};

const WIDTH: f64 = 440.0;
const ROW: f64 = 20.0;
const VISIBLE_ROWS: f64 = 9.0;
const MOST: usize = 200;

/// The list of `completion`, made when there is none yet.
fn list(completion: &Completion, mtm: MainThreadMarker) -> Retained<CompletionList> {
    completion
        .list
        .borrow_mut()
        .get_or_insert_with(|| {
            // SAFETY: NSObject's initializer, called once on the newly allocated object.
            unsafe { msg_send![super(CompletionList::alloc(mtm).set_ivars(ListIvars::default())), init] }
        })
        .clone()
}

/// The list of `completion`, if it is shown for `view`.
fn open_for(completion: &Completion, view: &dyn Editor) -> Option<Retained<CompletionList>> {
    let list = completion.list.borrow().clone()?;
    let showing = list.ivars().view.get() == Some(view.serial())
        && list.ivars().panel.borrow().as_ref().is_some_and(|p| p.isVisible());
    showing.then_some(list)
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$'
}

/// Where the word before UTF-16 offset `at` starts.
fn word_start(view: &dyn Editor, at: usize) -> usize {
    let string = view.string();
    let mut start = at;
    while start > 0 {
        let unit = string.characterAtIndex(start - 1);
        if !char::from_u32(u32::from(unit)).is_some_and(is_word) {
            break;
        }
        start -= 1;
    }
    start
}

/// Asks the servers and the snippets for completions at the cursor, as the menu command does; whether the list shows or
/// may still come.
pub(crate) fn complete(state: &LspState, view: &dyn Editor) -> bool {
    request(state, view, Ask::Invoked) || open_for(&state.completion, view).is_some()
}

/// Why completions are asked for.
enum Ask {
    /// The user asked.
    Invoked,
    /// A server wants to be asked again after the open list was typed on.
    Again,
    /// A character was typed that some servers registered.
    Trigger(String),
}

/// The servers, by slot, that a request with `trigger` goes to: all for an invoked completion, else those that
/// registered the character (E140).
fn addressed(trigger: Option<&str>, servers: &[(u64, Vec<String>)]) -> Vec<u64> {
    servers
        .iter()
        .filter(|(_, triggers)| trigger.is_none_or(|t| triggers.iter().any(|x| x == t)))
        .map(|(id, _)| *id)
        .collect()
}

/// Asks the servers of `view` that `ask` addresses for completions at the cursor, and for the user the snippets; the
/// list shows their answers. Whether one may still come.
fn request(state: &LspState, view: &dyn Editor, ask: Ask) -> bool {
    let invoked = matches!(ask, Ask::Invoked) && view.isEditable();
    let again = matches!(ask, Ask::Again);
    let trigger = match ask {
        Ask::Trigger(character) => Some(character),
        Ask::Invoked | Ask::Again => None,
    };
    let all = servers_of(state, view);
    let registered: Vec<(u64, Vec<String>)> = all
        .iter()
        .map(|(id, server, _)| {
            let triggers = server
                .capabilities()
                .and_then(|c| c.completion_provider)
                .and_then(|p| p.trigger_characters)
                .unwrap_or_default();
            (*id, triggers)
        })
        .collect();
    let wanted = addressed(trigger.as_deref(), &registered);
    let servers: Vec<_> = all.into_iter().filter(|(id, _, _)| wanted.contains(id)).collect();
    if servers.is_empty() && !invoked {
        return false;
    }
    let selection = view.selectedRange();
    let Some(position) = text::position(view.document().text(), selection.location) else {
        return false;
    };
    let shared = list(&state.completion, view.mtm());
    let asked = shared.ivars().asked.get() + 1;
    shared.ivars().asked.set(asked);
    shared.ivars().keeps_snippets.set(again);
    if invoked {
        *shared.ivars().selected.borrow_mut() = view.string().substringWithRange(selection).to_string();
    }
    let serial = view.lsp().borrow().serial;
    let pending = !servers.is_empty();
    let context = CompletionContext {
        trigger_kind: if trigger.is_some() {
            CompletionTriggerKind::TRIGGER_CHARACTER
        } else {
            CompletionTriggerKind::INVOKED
        },
        trigger_character: trigger,
    };
    for (origin, server, uri) in servers {
        let _ = server.completion(&uri, position, Some(context.clone()), move |answer| {
            let Ok(completions) = answer else { return };
            main_soon(move || {
                let Some(view) = editor::find_editor(serial) else {
                    return;
                };
                let answer = Answer::of_server(&Origin::Server(origin), completions);
                list(&state_of(&*view).completion, view.mtm()).show_from(&*view, asked, answer);
            });
        });
    }
    if !invoked {
        return pending;
    }
    let read = snippets::ask(state, view, move |templates| {
        if let Some(view) = editor::find_editor(serial) {
            let answer = snippets::answer(&templates);
            list(&state_of(&*view).completion, view.mtm()).show_from(&*view, asked, answer);
        }
    });
    pending || (read && shared.ivars().filled.get() != asked)
}

/// The user typed `typed` into `view`: the list filters or closes, a trigger character asks anew.
pub(crate) fn typed(state: &LspState, view: &dyn Editor, typed: &str) {
    if let Some(list) = open_for(&state.completion, view) {
        if typed.chars().all(is_word) || list.goes_on(view, typed) {
            if list.ivars().incomplete.get() {
                request(state, view, Ask::Again);
            } else {
                list.refilter();
            }
            return;
        }
        list.close();
    }
    let capabilities: Vec<_> = servers_of(state, view)
        .iter()
        .filter_map(|(_, server, _)| server.shared_capabilities())
        .collect();
    let mut triggers = capabilities
        .iter()
        .filter_map(|c| c.completion_provider.as_ref()?.trigger_characters.as_ref())
        .flatten()
        .peekable();
    if triggers.peek().is_none() {
        return;
    }
    let cursor = view.selectedRange().location;
    let from = cursor.saturating_sub(2);
    let before = view
        .string()
        .substringWithRange(objc2_foundation::NSRange::new(from, cursor - from))
        .to_string();
    if let Some(trigger) = triggers.find(|t| before.ends_with(t.as_str())) {
        request(state, view, Ask::Trigger(trigger.clone()));
    }
}

/// A command of the keyboard reached `view`; whether the list of `completion` or a snippet took it.
pub(crate) fn command(completion: &Completion, view: &dyn Editor, command: Sel) -> bool {
    if let Some(list) = open_for(completion, view) {
        let step = |by: isize| list.step(by);
        match command {
            c if c == sel!(moveDown:) => step(1),
            c if c == sel!(moveUp:) => step(-1),
            c if c == sel!(pageDown:) || c == sel!(scrollPageDown:) => step(8),
            c if c == sel!(pageUp:) || c == sel!(scrollPageUp:) => step(-8),
            c if c == sel!(insertNewline:) || c == sel!(insertTab:) => list.accept(),
            c if c == sel!(cancelOperation:) => list.close(),
            c if c == sel!(deleteBackward:) => return false,
            _ => {
                list.close();
                return false;
            }
        }
        return true;
    }
    if command == sel!(insertTab:) {
        return next_stop(view);
    }
    if command == sel!(cancelOperation:) {
        return view.lsp().borrow_mut().snippet.take().is_some();
    }
    false
}

/// After a command the editor ran itself, such as deleting backwards: the list of `completion` follows or closes.
pub(crate) fn after_command(completion: &Completion, view: &dyn Editor, command: Sel) {
    if let Some(list) = open_for(completion, view)
        && command == sel!(deleteBackward:)
    {
        if view.selectedRange().location < list.ivars().start.get() {
            list.close();
        } else {
            list.refilter();
        }
    }
}

/// The cursor of `view` settled: the list closes unless typing moved it there, which the list already followed.
pub(crate) fn moved(completion: &Completion, view: &dyn Editor) {
    if let Some(list) = open_for(completion, view) {
        let range = view.selectedRange();
        if (range.location, range.length) != list.ivars().followed.get() {
            list.close();
        }
    }
}

/// Closes the list of `completion` if it belongs to `view`.
pub(crate) fn dismiss_for(completion: &Completion, view: &dyn Editor) {
    if let Some(list) = open_for(completion, view) {
        list.close();
    }
}

/// Keeps the tab stops of a snippet on their text while it is edited.
pub(crate) fn shift(state: &mut ViewState, change: &Change) {
    if let Some(session) = &mut state.snippet {
        for place in session.stops.iter_mut().flatten() {
            follow(place, change);
        }
    }
}

/// Selects the next tab stop of the snippet being filled in; whether there was one.
fn next_stop(view: &dyn Editor) -> bool {
    let stop = {
        let mut state = view.lsp().borrow_mut();
        let Some(session) = &mut state.snippet else {
            return false;
        };
        if session.stops.is_empty() {
            state.snippet = None;
            return false;
        }
        let stop = session.stops.remove(0);
        if session.stops.is_empty() {
            state.snippet = None;
        }
        stop
    };
    view.select_places(stop);
    true
}

impl CompletionList {
    fn view(&self) -> Option<Box<dyn Editor>> {
        editor::find_editor(self.ivars().view.get()?)
    }

    /// Takes a source's `answer` to request `asked`, unless a later request or closing the list replaced it: the first
    /// answer of a request puts its items in place, later ones join them.
    fn show_from(&self, view: &dyn Editor, asked: u64, answer: Answer) {
        if self.ivars().asked.get() != asked {
            return;
        }
        if self.ivars().filled.get() == asked && self.view().is_some() {
            // The snippets came first and know no range, so the servers' first items say where the word starts.
            if !answer.items.is_empty() && self.ivars().origins.borrow().iter().all(Origin::is_snippet) {
                self.begin(start_of(view, &answer.items));
            }
            let chosen = self.chosen();
            self.ivars().items.borrow_mut().extend(answer.items);
            self.ivars().origins.borrow_mut().extend(answer.origins);
            if answer.incomplete {
                self.ivars().incomplete.set(true);
            }
            self.refilter();
            if let Some(index) = chosen {
                self.select(index);
            }
            return;
        }
        self.ivars().filled.set(asked);
        self.show(view, answer);
    }

    /// Takes the word being completed to start at the UTF-16 offset `start`, which every item is filtered by anew.
    fn begin(&self, start: usize) {
        self.ivars().start.set(start);
        *self.ivars().matched.borrow_mut() = (String::new(), 0, vec![]);
    }

    /// Puts `answer` in place of the list, or of the servers' items in it while `keeps_snippets`.
    fn show(&self, view: &dyn Editor, mut answer: Answer) {
        let start = start_of(view, &answer.items);
        self.ivars().view.set(Some(view.serial()));
        let mut items = self.ivars().items.borrow_mut();
        let mut origins = self.ivars().origins.borrow_mut();
        if self.ivars().keeps_snippets.take() {
            let old = items.drain(..).zip(origins.drain(..));
            for (item, origin) in old.filter(|(_, origin)| origin.is_snippet()) {
                answer.items.push(item);
                answer.origins.push(origin);
            }
        }
        *items = answer.items;
        *origins = answer.origins;
        drop((items, origins));
        self.ivars().keys.borrow_mut().clear();
        self.ivars().resolved.borrow_mut().clear();
        self.begin(start);
        self.ivars().incomplete.set(answer.incomplete);
        if self.ivars().panel.borrow().is_none() {
            self.build(view.mtm());
        }
        self.refilter();
    }

    /// Shows the items that match what was typed since the start of the word.
    fn refilter(&self) {
        let Some(view) = self.view() else { return };
        let start = self.ivars().start.get();
        let selection = view.selectedRange();
        let cursor = selection.location;
        self.ivars().followed.set((cursor, selection.length));
        if cursor < start {
            self.close();
            return;
        }
        let typed = view
            .string()
            .substringWithRange(objc2_foundation::NSRange::new(start, cursor - start))
            .to_string()
            .to_lowercase();
        let before = snippets::before(&*view);
        let items = self.ivars().items.borrow();
        let origins = self.ivars().origins.borrow();
        let is_snippet = |index: usize| origins.get(index).is_some_and(Origin::is_snippet);
        let mut keys = self.ivars().keys.borrow_mut();
        let known = keys.len();
        keys.extend(
            items[known.min(items.len())..]
                .iter()
                .map(|item| item.filter_text.as_deref().unwrap_or(&item.label).to_lowercase()),
        );
        let mut matched = self.ivars().matched.borrow_mut();
        let candidates: Vec<usize> = if typed.starts_with(matched.0.as_str()) && matched.1 <= items.len() {
            matched.2.iter().copied().chain(matched.1..items.len()).collect()
        } else {
            (0..items.len()).collect()
        };
        let mut ranked: Vec<(u8, &str, usize)> = candidates
            .into_iter()
            .filter_map(|index| {
                let (item, key) = (&items[index], &keys[index]);
                let place = if is_snippet(index) {
                    snippets::place(&before, &item.label)?
                } else if key.starts_with(&typed) {
                    snippets::SERVER_START
                } else if subsequence(&typed, key) {
                    snippets::SERVER_LETTERS
                } else {
                    return None;
                };
                Some((place, item.sort_text.as_deref().unwrap_or(&item.label), index))
            })
            .collect();
        let mut hits: Vec<usize> = ranked.iter().map(|(_, _, index)| *index).collect();
        hits.sort_unstable();
        *matched = (typed, items.len(), hits);
        drop((matched, keys));
        ranked.sort_by(|a, b| (a.0, a.1).cmp(&(b.0, b.1)));
        // A server's many items leave room for the snippets below them.
        let mut room = [MOST; 2];
        let shown: Vec<usize> = ranked
            .into_iter()
            .map(|(_, _, index)| index)
            .filter(|index| {
                let left = &mut room[usize::from(is_snippet(*index))];
                let fits = *left > 0;
                *left = left.saturating_sub(1);
                fits
            })
            .collect();
        drop((items, origins));
        let empty = shown.is_empty();
        *self.ivars().shown.borrow_mut() = shown;
        if empty {
            self.hide();
            return;
        }
        if let Some(table) = self.ivars().table.borrow().as_ref() {
            table.reloadData();
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
            table.scrollRowToVisible(0);
        }
        self.place(&*view);
    }

    fn build(&self, mtm: MainThreadMarker) {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, ROW * VISIBLE_ROWS)),
            NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: Switching it off keeps AppKit from releasing the panel behind Rust's back; the ivars own it.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setHasShadow(true);
        panel.setBackgroundColor(Some(&paint::window()));
        let table = NSTableView::new(mtm);
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("item"));
        column.setWidth(WIDTH);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Plain);
        table.setRowHeight(ROW);
        table.setIntercellSpacing(NSSize::new(0.0, 0.0));
        table.setRefusesFirstResponder(true);
        table.setBackgroundColor(&paint::raised());
        scale::follow(&table);
        let rows = TableRows::new(
            |me: &Self, _| me.ivars().shown.borrow().len(),
            |me, _, _, row| {
                let index = *me.ivars().shown.borrow().get(row)?;
                let items = me.ivars().items.borrow();
                Some(row_view(me.mtm(), items.get(index)?))
            },
        )
        .on_selection(Self::resolve_selected);
        TableSource::attach(&table, self, rows);
        // SAFETY: The table holds its target weakly, and the list, which lives as long as the `Completion` that owns
        // it, answers `rowClicked:`.
        unsafe {
            table.setTarget(Some(self));
            table.setAction(Some(sel!(rowClicked:)));
        }
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        if let Some(content) = panel.contentView() {
            content.addSubview(&scroll);
            ide_ui_common::util::pin_edges(&scroll, &content);
        }
        *self.ivars().panel.borrow_mut() = Some(panel);
        *self.ivars().table.borrow_mut() = Some(table);
    }

    /// Puts the panel below the start of the word, or above it where the screen ends.
    fn place(&self, view: &dyn Editor) {
        let Some(panel) = self.ivars().panel.borrow().clone() else {
            return;
        };
        let Some(window) = view.window() else { return };
        let start = self.ivars().start.get();
        let rows = f64::from(u32::try_from(self.ivars().shown.borrow().len()).unwrap_or(9)).min(VISIBLE_ROWS);
        let (width, height) = (scaled(WIDTH), scaled(rows * ROW + 4.0));
        let text_view: &NSTextView = view;
        // SAFETY: A range within the text; no actual range is asked for.
        let caret = unsafe {
            objc2_app_kit::NSTextInputClient::firstRectForCharacterRange_actualRange(
                text_view,
                objc2_foundation::NSRange::new(start, 0),
                std::ptr::null_mut(),
            )
        };
        let mut origin = NSPoint::new(caret.origin.x - 4.0, caret.origin.y - height - 2.0);
        if let Some(screen) = window.screen() {
            let visible = screen.visibleFrame();
            if origin.y < visible.origin.y {
                origin.y = caret.origin.y + caret.size.height + 2.0;
            }
            let last = visible.origin.x + visible.size.width - width;
            origin.x = origin.x.min(last).max(visible.origin.x);
        }
        panel.setFrame_display(NSRect::new(origin, NSSize::new(width, height)), true);
        if panel.parentWindow().is_none() {
            // SAFETY: The window keeps a weak reference to the panel, which the thread-local owns and `close` detaches.
            unsafe { window.addChildWindow_ordered(&panel, NSWindowOrderingMode::Above) };
        }
        panel.orderFront(None);
    }

    fn step(&self, by: isize) {
        let Some(table) = self.ivars().table.borrow().clone() else {
            return;
        };
        let count = isize::try_from(self.ivars().shown.borrow().len()).unwrap_or(0);
        let row = (table.selectedRow() + by).clamp(0, (count - 1).max(0));
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row.cast_unsigned()), false);
        table.scrollRowToVisible(row);
    }

    fn selected(&self) -> Option<usize> {
        let row = self.ivars().table.borrow().as_ref()?.selectedRow();
        self.ivars().shown.borrow().get(usize::try_from(row).ok()?).copied()
    }

    /// The item the user went to, not the one first in the list, as an index into the items.
    fn chosen(&self) -> Option<usize> {
        let row = self.ivars().table.borrow().as_ref()?.selectedRow();
        let shows = self.ivars().panel.borrow().as_ref().is_some_and(|p| p.isVisible());
        (shows && row > 0).then(|| self.selected()).flatten()
    }

    /// Selects the item `index` if it is shown.
    fn select(&self, index: usize) {
        let row = self.ivars().shown.borrow().iter().position(|shown| *shown == index);
        if let (Some(row), Some(table)) = (row, self.ivars().table.borrow().clone()) {
            table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
            table.scrollRowToVisible(isize::try_from(row).unwrap_or(0));
        }
    }

    /// Whether `typed`, which is no part of a word, goes on typing the prefix of a snippet in the list.
    fn goes_on(&self, view: &dyn Editor, typed: &str) -> bool {
        let before = snippets::before(view);
        let (items, origins) = (self.ivars().items.borrow(), self.ivars().origins.borrow());
        let mut rows = items.iter().zip(origins.iter());
        rows.any(|(item, origin)| origin.is_snippet() && snippets::goes_on(&before, typed, &item.label))
    }

    /// Asks the server for the details of the selected item, such as the import it needs.
    fn resolve_selected(&self) {
        let (Some(index), Some(view)) = (self.selected(), self.view()) else {
            return;
        };
        if self.ivars().resolved.borrow().contains_key(&index) {
            return;
        }
        let origin = self.ivars().origins.borrow().get(index).cloned();
        let state = state_of(&*view);
        let found = match origin {
            Some(Origin::Server(id)) => server_by_id(&state, &*view, id),
            Some(Origin::Snippet(_)) | None => return,
        };
        let Some((server, uri)) = found else { return };
        let Some(item) = self.ivars().items.borrow().get(index).cloned() else {
            return;
        };
        if let Some(previous) = self.ivars().resolving.borrow_mut().take() {
            previous.cancel();
        }
        let asked = self.ivars().asked.get();
        let ticket = server.resolve_completion(&uri, item, move |answer| {
            let Ok(item) = answer else { return };
            main_soon(move || {
                let Some(mtm) = ide_core::main_thread::marker() else {
                    return;
                };
                let list = list(&editor::state().completion, mtm);
                if list.ivars().asked.get() == asked {
                    list.ivars().resolved.borrow_mut().insert(index, item);
                }
            });
        });
        *self.ivars().resolving.borrow_mut() = ticket.ok();
    }

    pub(crate) fn accept(&self) {
        let (Some(index), Some(view)) = (self.selected(), self.view()) else {
            self.close();
            return;
        };
        let item = self
            .ivars()
            .resolved
            .borrow()
            .get(&index)
            .cloned()
            .or_else(|| self.ivars().items.borrow().get(index).cloned());
        let origin = self.ivars().origins.borrow().get(index).cloned();
        let start = self.ivars().start.get();
        self.close();
        if let Some(item) = item {
            if let Some(Origin::Snippet(template)) = origin {
                let (range, snippet) =
                    snippets::insertion(&*view, &template, &item.label, &self.ivars().selected.borrow());
                put(&*view, range, &snippet, vec![]);
            } else {
                insert(&*view, &item, start);
            }
            crate::signature::completed(&state_of(&*view), &*view);
        }
    }

    pub(crate) fn close(&self) {
        self.hide();
        self.ivars().asked.set(self.ivars().asked.get() + 1);
    }

    /// Takes the list off the screen while the answers of other servers to its request may still bring it back.
    fn hide(&self) {
        if let Some(panel) = self.ivars().panel.borrow().as_ref() {
            if let Some(parent) = panel.parentWindow() {
                parent.removeChildWindow(panel);
            }
            panel.orderOut(None);
        }
        if let Some(ticket) = self.ivars().resolving.borrow_mut().take() {
            ticket.cancel();
        }
    }
}

/// Whether the letters of `needle` appear in `haystack` in order.
fn subsequence(needle: &str, haystack: &str) -> bool {
    let mut letters = haystack.chars();
    needle.chars().all(|c| letters.any(|h| h == c))
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// Where the word that `items` complete at the cursor of `view` starts: as a server says, else as the editor sees it.
fn start_of(view: &dyn Editor, items: &[CompletionItem]) -> usize {
    let cursor = view.selectedRange().location;
    items
        .iter()
        .find_map(ide_lsp::insert_range)
        .map(|range| text::offset(view.document().text(), range.start))
        .filter(|start| *start <= cursor)
        .unwrap_or_else(|| word_start(view, cursor))
}

/// Inserts `item` over the word from `start` to the cursor with its extra edits.
fn insert(view: &dyn Editor, item: &CompletionItem, start: usize) {
    let insertion = ide_lsp::insertion(item);
    let cursor = view.selectedRange().location;
    let main_start = insertion
        .insert
        .map(|range| text::offset(view.document().text(), range.start))
        .unwrap_or(start)
        .min(cursor);
    let extra = crate::edits::ranges(view, item.additional_text_edits.as_deref().unwrap_or_default());
    put(view, main_start..cursor, &insertion.snippet, extra);
}

/// Puts `snippet` in place of the UTF-16 range `main`, with the edits `extra` elsewhere, as one undoable step, and
/// selects its first tab stop.
fn put(view: &dyn Editor, main: Range<usize>, snippet: &Snippet, extra: Vec<(Range<usize>, String)>) {
    let mut edits = vec![(main.clone(), snippet.text.clone())];
    let shift: isize = extra
        .iter()
        .filter(|(range, _)| range.end <= main.start)
        .map(|(range, text)| isize::try_from(utf16_len(text)).unwrap_or(0) - isize::try_from(range.len()).unwrap_or(0))
        .sum();
    edits.extend(
        extra
            .into_iter()
            .filter(|(range, _)| range.end <= main.start || range.start >= main.end),
    );
    crate::edits::apply_text_edits(view, edits);
    let base = main.start.saturating_add_signed(shift);
    let base = u32::try_from(base).unwrap_or(u32::MAX);
    let place = |at: u32| usize::try_from(base.saturating_add(at)).unwrap_or(0);
    let mut stops: Vec<Vec<Range<usize>>> = snippet
        .tabstops
        .iter()
        .filter(|stop| !stop.spans.is_empty())
        .map(|stop| {
            stop.spans
                .iter()
                .map(|span| place(span.start)..place(span.end))
                .collect()
        })
        .collect();
    if stops.is_empty() {
        return;
    }
    let first = stops.remove(0);
    view.select_places(first);
    view.lsp().borrow_mut().snippet = (!stops.is_empty()).then_some(Session { stops });
}

fn row_view(mtm: MainThreadMarker, item: &CompletionItem) -> Retained<NSView> {
    let name = label(mtm, &item.label);
    name.setFont(Some(&crate::host::code_font(12.0)));
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let detail_text = item
        .label_details
        .as_ref()
        .and_then(|d| d.description.clone().or_else(|| d.detail.clone()))
        .or_else(|| item.detail.clone())
        .unwrap_or_default();
    let detail = label(mtm, detail_text.lines().next().unwrap_or_default());
    detail.setFont(Some(&style::small()));
    detail.setTextColor(Some(&paint::text_muted()));
    detail.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let cell = NSView::new(mtm);
    for field in [&name, &detail] {
        cell.addSubview(field);
        field.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    detail.setContentCompressionResistancePriority_forOrientation(
        250.0,
        objc2_app_kit::NSLayoutConstraintOrientation::Horizontal,
    );
    activate([
        name.leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 8.0),
        name.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        detail
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&name.trailingAnchor(), 12.0),
        detail
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&cell.trailingAnchor(), -8.0),
        detail.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    scale::follow(&cell);
    cell
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

#[cfg(test)]
mod tests {
    use super::addressed;

    #[test]
    fn a_trigger_character_reaches_only_the_servers_that_registered_it() {
        let servers = [
            (1, vec![".".to_string(), ":".to_string()]),
            (2, vec!["!".to_string(), ">".to_string()]),
            (3, Vec::new()),
        ];
        assert_eq!(addressed(Some("."), &servers), [1]);
        assert_eq!(addressed(Some(">"), &servers), [2]);
        assert_eq!(addressed(Some("#"), &servers), Vec::<u64>::new());
        assert_eq!(addressed(None, &servers), [1, 2, 3]);
    }
}
