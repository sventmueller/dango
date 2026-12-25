//! Going places: to a definition (⌘-click or the menu), an implementation, a type definition or a declaration, to
//! the uses of a symbol in a list, to a symbol of the file through a menu at the cursor, and from problem to problem.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};

use ide_core::LockIgnoringPoison;

use ide_lsp::lsp_types::{DocumentSymbol, Location, Position, Range as LspRange, SymbolKind, Uri};
use ide_lsp::{Server, offsets as text};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSControlTextEditingDelegate, NSFont, NSLineBreakMode, NSMenu, NSPanel, NSScrollView,
    NSTableColumn, NSTableView, NSTableViewStyle, NSView, NSWindowStyleMask,
};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::{t, tf};

use crate::LspState;
use crate::editor::{Editor, SymbolRow, state_of};
use crate::held::marks::Severity;
use crate::held::navigation::Entry;
use crate::held::search::{Asked, Ended, Ending, Now, SearchId};
use crate::host as editor;
use crate::servers::{server_offering, servers_in_turn};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::ui_size::{self, scaled};
use ide_ui_common::util::{activate, guarded, item, label, main_soon, ns, set_action};
use ide_ui_common::workspace_host::{Files, Workspace, WorkspaceId};
mod listing;
#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub use selftest_probe::*;

/// Goes to the definition of the symbol at the cursor.
pub fn definition(view: &dyn Editor) {
    go_to(view, Goto::Definition);
}

/// Goes to the definition of the symbol at UTF-16 offset `index`, or lists them when there are several.
pub(crate) fn definition_at(state: &LspState, view: &dyn Editor, index: usize) {
    go_to_at(state, view, index, Goto::Definition);
}

/// Where the editor can go from a symbol.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goto {
    Definition,
    Implementation,
    TypeDefinition,
    Declaration,
}

impl Goto {
    /// The menu command that goes there.
    fn action(self) -> objc2::runtime::Sel {
        match self {
            Goto::Definition => sel!(ideDefinition:),
            Goto::Implementation => sel!(ideImplementation:),
            Goto::TypeDefinition => sel!(ideTypeDefinition:),
            Goto::Declaration => sel!(ideDeclaration:),
        }
    }

    /// The server's capability and request behind it.
    fn capability(self) -> (&'static str, &'static str) {
        match self {
            Goto::Definition => ("definitionProvider", "textDocument/definition"),
            Goto::Implementation => ("implementationProvider", "textDocument/implementation"),
            Goto::TypeDefinition => ("typeDefinitionProvider", "textDocument/typeDefinition"),
            Goto::Declaration => ("declarationProvider", "textDocument/declaration"),
        }
    }

    /// The title of the list of several places.
    fn title(self, count: usize) -> String {
        let count = count.to_string();
        match self {
            Goto::Definition => tf("{} Definitionen", &[&count]),
            Goto::Implementation => tf("{} Implementierungen", &[&count]),
            Goto::TypeDefinition => tf("{} Typdefinitionen", &[&count]),
            Goto::Declaration => tf("{} Deklarationen", &[&count]),
        }
    }
}

/// Whether the server of `view` offers what the menu command `action` asks for; `None` for the commands this module
/// does not check.
pub(super) fn offered(state: &LspState, view: &dyn Editor, action: objc2::runtime::Sel) -> Option<bool> {
    let goto = [Goto::Implementation, Goto::TypeDefinition, Goto::Declaration];
    let (capability, method) = match goto.into_iter().find(|g| g.action() == action) {
        Some(goto) => goto.capability(),
        None if action == sel!(ideCallHierarchy:) => ("callHierarchyProvider", "textDocument/prepareCallHierarchy"),
        None if action == sel!(ideTypeHierarchy:) => ("typeHierarchyProvider", "textDocument/prepareTypeHierarchy"),
        None => return None,
    };
    Some(server_offering(state, view, capability, method).is_some_and(|(server, _)| server.offers(capability, method)))
}

/// Goes to where `goto` leads from the symbol at the cursor.
pub fn go_to(view: &dyn Editor, goto: Goto) {
    go_to_at(&state_of(view), view, view.selectedRange().location, goto);
}

/// Goes to where `goto` leads from the symbol at UTF-16 offset `index`, or lists the places when there are several.
fn go_to_at(state: &LspState, view: &dyn Editor, index: usize, goto: Goto) {
    let (capability, method) = goto.capability();
    let servers = servers_in_turn(state, view, capability, method);
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    if !servers.is_empty() {
        let (id, serial) = begin(state, view);
        ask_where(state, (id, serial), position, goto, servers);
    }
}

/// Asks the first of `servers` where `goto` leads from `position` for the search `asked`, and the next where it knows no
/// place.
fn ask_where(
    state: &LspState,
    asked: (SearchId, crate::EditorSerial),
    position: Position,
    goto: Goto,
    mut servers: VecDeque<(Server, Uri)>,
) {
    let (id, serial) = asked;
    let Some((server, uri)) = servers.pop_front() else {
        return end(state, id, Ending::Empty);
    };
    let reply = move |answer: Result<Vec<ide_lsp::lsp_types::LocationLink>, ide_lsp::Error>| {
        let links = answer.ok();
        main_soon(move || {
            let Some((view, state)) = answered(serial, id) else {
                return;
            };
            if !servers.is_empty() && links.as_ref().is_none_or(Vec::is_empty) {
                return ask_where(&state, asked, position, goto, servers);
            }
            let Some(links) = links else {
                return end(&state, id, Ending::Error);
            };
            let locations: Vec<Location> = links
                .into_iter()
                .map(|l| Location::new(l.target_uri, l.target_selection_range))
                .collect();
            match locations.as_slice() {
                [] => end(&state, id, Ending::Empty),
                [one] => {
                    end(&state, id, Ending::Shown);
                    go(&*view, one);
                }
                _ => list(&state, &*view, id, &goto.title(locations.len()), locations),
            }
        });
    };
    let asked = match goto {
        Goto::Definition => server.definition(&uri, position, reply),
        Goto::Implementation => server.implementation(&uri, position, reply),
        Goto::TypeDefinition => server.type_definition(&uri, position, reply),
        Goto::Declaration => server.declaration(&uri, position, reply),
    };
    hold(state, id, asked);
}

/// Lists the uses of the symbol at the cursor.
pub fn references(view: &dyn Editor) {
    let state = state_of(view);
    let servers = servers_in_turn(&state, view, "referencesProvider", "textDocument/references");
    let index = view.selectedRange().location;
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    if !servers.is_empty() {
        let (id, serial) = begin(&state, view);
        ask_references(&state, (id, serial), position, servers);
    }
}

/// Asks the first of `servers` for the uses of the symbol at `position` for the search `asked`, and the next where it
/// knows none.
fn ask_references(
    state: &LspState,
    asked: (SearchId, crate::EditorSerial),
    position: Position,
    mut servers: VecDeque<(Server, Uri)>,
) {
    let (id, serial) = asked;
    let Some((server, uri)) = servers.pop_front() else {
        return end(state, id, Ending::Empty);
    };
    let ticket = server.references(&uri, position, true, move |answer| {
        let locations = answer.ok();
        main_soon(move || {
            let Some((view, state)) = answered(serial, id) else {
                return;
            };
            if !servers.is_empty() && locations.as_ref().is_none_or(Vec::is_empty) {
                return ask_references(&state, asked, position, servers);
            }
            let locations = match locations {
                None => return end(&state, id, Ending::Error),
                Some(found) if found.is_empty() => return end(&state, id, Ending::Empty),
                Some(found) => found,
            };
            let title = match locations.len() {
                1 => t("1 Verwendung").to_string(),
                n => tf("{} Verwendungen", &[&n.to_string()]),
            };
            list(&state, &*view, id, &title, locations);
        });
    });
    hold(state, id, ticket);
}

/// Lists `locations` under `title` as a code lens's command hands them over, or goes to the only one; none beeps.
pub(crate) fn show_places(view: &dyn Editor, title: &str, locations: Vec<Location>) {
    let state = state_of(view);
    let (id, _) = begin(&state, view);
    match locations.as_slice() {
        [] => end(&state, id, Ending::Empty),
        [one] => {
            end(&state, id, Ending::Shown);
            go(view, one);
        }
        _ => list(&state, view, id, title, locations),
    }
}

/// Starts a search for `view`, which aborts the one before; its id, and the editor's serial for the answer.
fn begin(state: &LspState, view: &dyn Editor) -> (SearchId, crate::EditorSerial) {
    let serial = view.lsp().borrow().serial;
    let asked = Asked {
        serial,
        revision: view.document().revision(),
    };
    let (id, aborted) = state.location_sheet.searches.borrow_mut().begin(asked);
    finish(aborted);
    (id, serial)
}

/// Keeps the server request of search `id` to cancel with the search, or ends the search when the server could not
/// be asked.
fn hold(state: &LspState, id: SearchId, asked: Result<ide_lsp::Ticket, ide_lsp::Error>) {
    let Ok(ticket) = asked else {
        return end(state, id, Ending::Error);
    };
    let late = state.location_sheet.searches.borrow_mut().hold(id, ticket);
    if let Some(ticket) = late {
        ticket.cancel();
    }
}

/// The editor `serial` and the crate's state while an answer to search `id` still counts: the editor's text is
/// unchanged and its tab in front; else the search ends as stale, unless it ended before.
fn answered(serial: crate::EditorSerial, id: SearchId) -> Option<(Box<dyn Editor>, std::rc::Rc<LspState>)> {
    let view = editor::find_editor(serial)?;
    let state = state_of(&*view);
    let now = Now {
        revision: view.document().revision(),
        in_view: !ide_ui_common::panel::out_of_view(&view),
    };
    let checked = state.location_sheet.searches.borrow_mut().check(id, Some(now));
    match checked {
        Ok(()) => Some((view, state)),
        Err(ended) => {
            finish(ended);
            None
        }
    }
}

/// Ends search `id` as `ending`, unless it ended before.
fn end(state: &LspState, id: SearchId, ending: Ending) {
    let ended = state.location_sheet.searches.borrow_mut().end(id, ending);
    finish(ended);
}

/// The document of `view` changed or its editor closes: an answer to its search would no longer fit.
pub(crate) fn forget(state: &LspState, view: &dyn Editor) {
    let serial = view.lsp().borrow().serial;
    let ended = state
        .location_sheet
        .searches
        .borrow_mut()
        .end_for(serial, Ending::Stale);
    finish(ended);
}

/// Cancels the request of a search that ended, and beeps when it ended without anything to show.
fn finish(ended: Option<Ended>) {
    let Some(ended) = ended else { return };
    if let Some(ticket) = ended.ticket {
        ticket.cancel();
    }
    if matches!(ended.ending, Ending::Empty | Ending::Error | Ending::Overloaded) {
        beep();
    }
}

fn beep() {
    objc2_app_kit::NSBeep();
}

fn go(view: &dyn Editor, location: &Location) {
    let Some(path) = ide_lsp::uri::to_path(&location.uri) else {
        return;
    };
    let Some(window) = view.workspace_id() else { return };
    open_at(window, &path, location.range);
}

/// Opens `path` in the window `window`, or brings its editor forward, and selects `range`.
pub fn open_at(window: WorkspaceId, path: &Path, range: LspRange) -> bool {
    Workspace::new(window).open_file(path);
    let Some(target) = editor::editor_in(window, path) else {
        return editor::when_editor_ready(window, path, Box::new(move |target| select_at(&*target, range)));
    };
    select_at(&*target, range);
    true
}

fn select_at(target: &dyn Editor, range: LspRange) {
    let selection = text::range(target.document().text(), range);
    let range = NSRange::new(selection.start, selection.end - selection.start);
    target.setSelectedRange(range);
    target.scrollRangeToVisible(range);
    if let Some(window) = target.window() {
        window.makeFirstResponder(Some(&**target));
    }
}

/// Shows `path` with `selection` in the window of `folder`, as a server may ask.
pub(crate) fn show(folder: &Path, path: &Path, selection: Option<LspRange>) -> bool {
    let Some(window) = ide_ui_common::workbench::for_project(folder) else {
        return false;
    };
    open_at(window.id(), path, selection.unwrap_or_default())
}

/// Jumps to the next problem after the cursor, or the one before it, and shows its message.
pub fn next_problem(view: &dyn Editor, forward: bool) {
    let cursor = view.selectedRange().location;
    let target = {
        let state = view.lsp().borrow();
        let marks: Vec<_> = state
            .marks
            .iter()
            .filter(|m| m.item.severity >= Severity::Warning)
            .collect();
        let found = if forward {
            marks.iter().find(|m| m.range().start > cursor).or(marks.first())
        } else {
            marks.iter().rev().find(|m| m.range().start < cursor).or(marks.last())
        };
        found.map(|m| (m.range(), m.item.message.clone()))
    };
    let Some((range, message)) = target else {
        beep();
        return;
    };
    view.setSelectedRange(NSRange::new(range.start, 0));
    view.scrollRangeToVisible(NSRange::new(range.start, range.len()));
    crate::hover::show(view, range, &message);
}

/// The symbols of the file in a menu at the cursor; choosing one goes there. They come from the server, and from the
/// editor's own parse when no server serves the file or the server knows none (E233).
pub fn symbols(view: &dyn Editor) {
    let state = state_of(view);
    let symbols = server_offering(&state, view, "documentSymbolProvider", "textDocument/documentSymbol");
    let Some((server, uri)) = symbols else {
        parsed_symbols(view);
        return;
    };
    let (id, serial) = begin(&state, view);
    let asked = server.document_symbols(&uri, move |answer| {
        let symbols = answer.unwrap_or_default();
        main_soon(move || {
            let Some((view, state)) = answered(serial, id) else {
                return;
            };
            let rows = if symbols.is_empty() {
                view.parsed_symbols()
            } else {
                symbol_rows(&*view, &symbols)
            };
            if rows.is_empty() {
                return end(&state, id, Ending::Empty);
            }
            end(&state, id, Ending::Shown);
            show_symbols(&*view, &rows);
        });
    });
    hold(&state, id, asked);
}

/// The symbols of the editor's own parse in the menu, or a beep when it found none.
fn parsed_symbols(view: &dyn Editor) {
    let rows = view.parsed_symbols();
    if rows.is_empty() {
        beep();
    } else {
        show_symbols(view, &rows);
    }
}

fn symbol_rows(view: &dyn Editor, symbols: &[DocumentSymbol]) -> Vec<SymbolRow> {
    let mut entries = vec![];
    flatten(symbols, 0, &mut entries);
    let text = view.document();
    entries
        .into_iter()
        .map(|(depth, symbol)| SymbolRow {
            depth,
            kind: symbol.kind,
            name: symbol.name.clone(),
            offset: text::offset(text.text(), symbol.selection_range.start),
        })
        .collect()
}

/// `rows` in a menu at the cursor; choosing one goes there.
fn show_symbols(view: &dyn Editor, rows: &[SymbolRow]) {
    let mtm = view.mtm();
    let menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &ns(t("Symbole")));
    for row in rows {
        let title = format!("{} {}", kind_name(row.kind), row.name);
        let entry = item(mtm, &title, Some(sel!(ideJumpToOffset:)), "");
        entry.setIndentationLevel(isize::try_from(row.depth.min(15)).unwrap_or(0));
        entry.setTag(isize::try_from(row.offset).unwrap_or(0));
        menu.addItem(&entry);
    }
    // A tracking menu takes the keyboard even from the app in front, which a self-test must never do
    // (docs/development.md); the scenario chooses from the menu it built instead.
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some() {
        state_of(view).location_sheet.symbols.replace(Some(menu));
        return;
    }
    let cursor = view.selectedRange().location;
    let at = crate::hover::rect_of(view, cursor..cursor + 1).map_or(NSPoint::new(0.0, 0.0), |r| {
        NSPoint::new(r.origin.x, r.origin.y + r.size.height)
    });
    menu.popUpMenuPositioningItem_atLocation_inView(None, at, Some(view));
}

fn flatten<'a>(symbols: &'a [DocumentSymbol], depth: usize, out: &mut Vec<(usize, &'a DocumentSymbol)>) {
    for symbol in symbols {
        out.push((depth, symbol));
        if let Some(children) = &symbol.children {
            flatten(children, depth + 1, out);
        }
    }
}

/// A short word for the kind of symbol, which code does not translate.
fn kind_name(kind: SymbolKind) -> &'static str {
    match kind {
        SymbolKind::FUNCTION | SymbolKind::METHOD | SymbolKind::CONSTRUCTOR => "ƒ",
        SymbolKind::STRUCT | SymbolKind::CLASS | SymbolKind::INTERFACE | SymbolKind::ENUM => "◆",
        SymbolKind::MODULE | SymbolKind::NAMESPACE | SymbolKind::PACKAGE => "▢",
        SymbolKind::FIELD | SymbolKind::PROPERTY | SymbolKind::ENUM_MEMBER => "·",
        SymbolKind::CONSTANT | SymbolKind::VARIABLE => "•",
        _ => "‣",
    }
}

/// Selects UTF-16 offset `offset` of `view`, as a symbol's menu item asks.
pub fn jump_to(view: &dyn Editor, offset: usize) {
    let range = NSRange::new(offset.min(view.document().text().len_utf16()), 0);
    view.setSelectedRange(range);
    view.scrollRangeToVisible(range);
}

pub(crate) struct SheetIvars {
    /// The window it shows over, by its id.
    window: WorkspaceId,
    /// The crate's state, which holds the sheet while it shows.
    state: std::rc::Weak<LspState>,
    entries: RefCell<Vec<Entry>>,
    sheet: RefCell<Option<Retained<NSPanel>>>,
    table: RefCell<Option<Retained<NSTableView>>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `LocationSheet` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDELocationSheet"]
    #[ivars = SheetIvars]
    pub(crate) struct LocationSheet;

    unsafe impl NSObjectProtocol for LocationSheet {}

    unsafe impl NSControlTextEditingDelegate for LocationSheet {}

    impl LocationSheet {
        #[unsafe(method(ideOpenLocation:))]
        fn open_location(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_selected());
        }

        #[unsafe(method(ideCloseLocations:))]
        fn close_locations(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }
);

/// Lists `locations`, the answer to search `id`, in a sheet of `view`'s window; Return or a double click goes to one.
/// The rows are prepared on the disk lane, which reads the lines of files no editor shows, or when it has no room on
/// the work lane without them.
fn list(state: &LspState, view: &dyn Editor, id: SearchId, title: &str, locations: Vec<Location>) {
    if view.workspace_id().is_none() {
        return end(state, id, Ending::Stale);
    }
    let root = view.project_root().unwrap_or_default();
    let serial = view.lsp().borrow().serial;
    let job = Arc::new(Mutex::new(Some((root, locations, open_texts()))));
    for (lane, read) in [(&ide_core::lane::DISK, true), (&ide_core::lane::WORK, false)] {
        let (job, title) = (Arc::clone(&job), title.to_string());
        let prepare = move || {
            let taken = job.lock_ignoring_poison().take();
            taken.map(|(root, locations, open)| listing::entries(&root, locations, &open, read))
        };
        let queued = lane.ask(prepare, move |found| {
            main_soon(move || prepared(serial, id, &title, found.flatten()));
        });
        if queued.is_ok() {
            return;
        }
    }
    end(state, id, Ending::Overloaded);
}

/// The texts of the open editors by their file, each shared with its editor in constant time.
fn open_texts() -> listing::Open {
    let mut open = listing::Open::new();
    for editor in editor::all_editors() {
        let document = editor.document();
        if let Some(path) = document.path()
            && !open.contains_key(path)
        {
            open.insert(path.to_path_buf(), document.text().clone());
        }
    }
    open
}

/// The rows of search `id` are ready, or `None` after a panic; they show while the answer still counts.
fn prepared(serial: crate::EditorSerial, id: SearchId, title: &str, found: Option<Vec<Entry>>) {
    let Some((view, state)) = answered(serial, id) else {
        return;
    };
    let Some(found) = found else {
        return end(&state, id, Ending::Error);
    };
    let shown = show_sheet(&*view, title, found);
    end(&state, id, if shown { Ending::Shown } else { Ending::Stale });
}

fn show_sheet(view: &dyn Editor, title: &str, entries: Vec<Entry>) -> bool {
    let (Some(id), Some(window)) = (view.workspace_id(), view.window()) else {
        return false;
    };
    let mtm = view.mtm();
    let state = state_of(view);
    let sheet = LocationSheet::alloc(mtm).set_ivars(SheetIvars {
        window: id,
        state: std::rc::Rc::downgrade(&state),
        entries: RefCell::new(entries),
        sheet: RefCell::new(None),
        table: RefCell::new(None),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<LocationSheet> = unsafe { msg_send![super(sheet), init] };
    let panel = sheet.build(mtm, title);
    *state.location_sheet.sheet.borrow_mut() = Some(sheet.clone().into_super());
    window.beginSheet_completionHandler(&panel, None);
    if let Some(table) = sheet.ivars().table.borrow().as_ref() {
        panel.makeFirstResponder(Some(table));
    }
    true
}

impl LocationSheet {
    fn build(&self, mtm: MainThreadMarker, title: &str) -> Retained<NSPanel> {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(scaled(640.0), scaled(360.0))),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        );
        // SAFETY: Switching it off keeps AppKit from releasing the panel behind Rust's back; the ivars own it.
        unsafe { panel.setReleasedWhenClosed(false) };
        let heading = label(mtm, title);
        heading.setFont(Some(&NSFont::boldSystemFontOfSize(ide_ui_common::style::HEADING)));
        let table = NSTableView::new(mtm);
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("location"));
        column.setWidth(600.0);
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Inset);
        table.setRowHeight(22.0);
        let rows = TableRows::new(
            |me: &Self, _| me.ivars().entries.borrow().len(),
            |me, _, _, row| {
                let entries = me.ivars().entries.borrow();
                let field = label(me.mtm(), &entries.get(row)?.title);
                ui_size::set_font(&field, &crate::host::code_font(12.0));
                field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                Some(field.into_super().into_super())
            },
        );
        TableSource::attach(&table, self, rows);
        ide_ui_common::util::set_double_action(&table, self, sel!(ideOpenLocation:));
        table.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        // SAFETY: A nil target until `set_action` below checks that this object answers the action.
        let open = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Öffnen")), None, None, mtm) };
        set_action(&open, self, sel!(ideOpenLocation:));
        open.setKeyEquivalent(&ns("\r"));
        // SAFETY: A nil target and action until `set_action` below aims the button at this object, which answers it.
        let close = unsafe { NSButton::buttonWithTitle_target_action(&ns(t("Schließen")), None, None, mtm) };
        set_action(&close, self, sel!(ideCloseLocations:));
        close.setKeyEquivalent(&ns("\u{1b}"));
        let Some(content) = panel.contentView() else {
            return panel;
        };
        for view in [&*heading as &NSView, &scroll, &open, &close] {
            content.addSubview(view);
            view.setTranslatesAutoresizingMaskIntoConstraints(false);
        }
        activate([
            heading
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 16.0),
            heading
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 14.0),
            scroll
                .leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 12.0),
            scroll
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -12.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&heading.bottomAnchor(), 10.0),
            scroll
                .bottomAnchor()
                .constraintEqualToAnchor_constant(&open.topAnchor(), -12.0),
            open.trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -16.0),
            open.bottomAnchor()
                .constraintEqualToAnchor_constant(&content.bottomAnchor(), -14.0),
            close
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&open.leadingAnchor(), -10.0),
            close.centerYAnchor().constraintEqualToAnchor(&open.centerYAnchor()),
        ]);
        ide_ui_common::scale::follow(&content);
        *self.ivars().sheet.borrow_mut() = Some(panel.clone());
        *self.ivars().table.borrow_mut() = Some(table);
        panel
    }

    fn open_selected(&self) {
        let row = self.ivars().table.borrow().as_ref().map_or(-1, |t| t.selectedRow());
        let target = usize::try_from(row)
            .ok()
            .and_then(|i| self.ivars().entries.borrow().get(i).map(|e| (e.path.clone(), e.range)));
        self.close();
        if let Some((path, range)) = target {
            open_at(self.ivars().window, &path, range);
        }
    }

    fn close(&self) {
        if let Some(sheet) = self.ivars().sheet.borrow().as_ref()
            && let Some(parent) = sheet.sheetParent()
        {
            parent.endSheet(sheet);
        }
        if let Some(state) = self.ivars().state.upgrade() {
            state.location_sheet.sheet.borrow_mut().take();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(name: &str, kind: u32, children: serde_json::Value) -> serde_json::Value {
        let range = serde_json::json!({"start": {"line": 0, "character": 0}, "end": {"line": 0, "character": 1}});
        serde_json::json!({"name": name, "kind": kind, "range": range, "selectionRange": range, "children": children})
    }

    #[test]
    fn nested_symbols_list_in_order_with_their_depth_and_a_mark_for_their_kind() {
        let tree = serde_json::json!([
            symbol(
                "Shape",
                23,
                serde_json::json!([
                    symbol("area", 6, serde_json::json!([])),
                    symbol("sides", 8, serde_json::json!([]))
                ])
            ),
            symbol(
                "main",
                12,
                serde_json::json!([symbol("LIMIT", 14, serde_json::json!([]))])
            ),
            symbol("util", 2, serde_json::json!([])),
            symbol("T", 26, serde_json::json!([])),
        ]);
        let symbols: Vec<DocumentSymbol> = serde_json::from_value(tree).unwrap();
        let mut entries = vec![];
        flatten(&symbols, 0, &mut entries);
        let shown: Vec<(usize, String)> = entries
            .iter()
            .map(|(depth, s)| (*depth, format!("{} {}", kind_name(s.kind), s.name)))
            .collect();
        let expected = [
            (0, "◆ Shape"),
            (1, "ƒ area"),
            (1, "· sides"),
            (0, "ƒ main"),
            (1, "• LIMIT"),
            (0, "▢ util"),
            (0, "‣ T"),
        ];
        assert_eq!(shown, expected.map(|(depth, title)| (depth, title.to_string())));
    }
}
