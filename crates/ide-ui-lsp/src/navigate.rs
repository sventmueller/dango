//! Going places: to a definition (⌘-click or the menu), an implementation, a type definition or a declaration, to
//! the uses of a symbol in a list, to a symbol of the file through a menu at the cursor, and from problem to problem.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use ide_lsp::lsp_types::{DocumentSymbol, Location, Range as LspRange, SymbolKind};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBackingStoreType, NSButton, NSControlTextEditingDelegate, NSFont, NSLineBreakMode, NSMenu, NSPanel, NSScrollView,
    NSTableColumn, NSTableView, NSTableViewDataSource, NSTableViewDelegate, NSTableViewStyle, NSView,
    NSWindowStyleMask,
};
use objc2_foundation::{NSIndexSet, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::decorate::Severity;
use super::{LspState, server_of, text};
use crate::editor::Editor;
use crate::host as editor;
use ide_ui_common::util::{activate, guarded, item, label, main_soon, ns, set_action};
use ide_ui_common::workspace_host::{Files, Workspace, WorkspaceId};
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
#[expect(missing_docs, reason = "the names say it")]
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
    Some(server_of(state, view).is_some_and(|(server, _)| server.offers(capability, method)))
}

/// Goes to where `goto` leads from the symbol at the cursor.
pub fn go_to(view: &dyn Editor, goto: Goto) {
    go_to_at(&editor::state(), view, view.selectedRange().location, goto);
}

/// Goes to where `goto` leads from the symbol at UTF-16 offset `index`, or lists the places when there are several.
fn go_to_at(state: &LspState, view: &dyn Editor, index: usize, goto: Goto) {
    let Some((server, uri)) = server_of(state, view) else {
        return;
    };
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let reply = move |answer: Result<Vec<ide_lsp::lsp_types::LocationLink>, ide_lsp::Error>| {
        let links = answer.unwrap_or_default();
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            let locations: Vec<Location> = links
                .into_iter()
                .map(|l| Location::new(l.target_uri, l.target_selection_range))
                .collect();
            match locations.as_slice() {
                [] => beep(),
                [one] => go(&*view, one),
                _ => list(&*view, &goto.title(locations.len()), locations),
            }
        });
    };
    let asked = match goto {
        Goto::Definition => server.definition(&uri, position, reply),
        Goto::Implementation => server.implementation(&uri, position, reply),
        Goto::TypeDefinition => server.type_definition(&uri, position, reply),
        Goto::Declaration => server.declaration(&uri, position, reply),
    };
    if asked.is_err() {
        beep();
    }
}

/// Lists the uses of the symbol at the cursor.
pub fn references(view: &dyn Editor) {
    let Some((server, uri)) = server_of(&editor::state(), view) else {
        return;
    };
    let index = view.selectedRange().location;
    let Some(position) = text::position(view.document().text(), index) else {
        return;
    };
    let serial = view.lsp().borrow().serial;
    let _ = server.references(&uri, position, true, move |answer| {
        let locations = answer.unwrap_or_default();
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            if locations.is_empty() {
                beep();
                return;
            }
            let title = match locations.len() {
                1 => t("1 Verwendung").to_string(),
                n => tf("{} Verwendungen", &[&n.to_string()]),
            };
            list(&*view, &title, locations);
        });
    });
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
        let marks: Vec<_> = state.marks.iter().filter(|m| m.severity >= Severity::Warning).collect();
        let found = if forward {
            marks.iter().find(|m| m.range.start > cursor).or(marks.first())
        } else {
            marks.iter().rev().find(|m| m.range.start < cursor).or(marks.last())
        };
        found.map(|m| (m.range.clone(), m.message.clone()))
    };
    let Some((range, message)) = target else {
        beep();
        return;
    };
    view.setSelectedRange(NSRange::new(range.start, 0));
    view.scrollRangeToVisible(NSRange::new(range.start, range.len()));
    super::hover::show(view, range, &message);
}

/// The symbols of the file in a menu at the cursor; choosing one goes there. They come from the server, and from the
/// editor's own parse when no server serves the file or the server knows none (E233).
pub fn symbols(view: &dyn Editor) {
    let Some((server, uri)) = server_of(&editor::state(), view) else {
        parsed_symbols(view);
        return;
    };
    let serial = view.lsp().borrow().serial;
    let _ = server.document_symbols(&uri, move |answer| {
        let symbols = answer.unwrap_or_default();
        main_soon(move || {
            let Some(view) = editor::find_editor(serial) else {
                return;
            };
            if symbols.is_empty() {
                parsed_symbols(&*view);
                return;
            }
            symbol_menu(&*view, &symbols);
        });
    });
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

/// A symbol as the menu of the file's symbols lists it.
pub struct SymbolRow {
    /// How many symbols it is inside.
    pub depth: usize,
    /// What it is.
    pub kind: SymbolKind,
    /// Its name.
    pub name: String,
    /// The UTF-16 offset of its name, where choosing it goes.
    pub offset: usize,
}

fn symbol_menu(view: &dyn Editor, symbols: &[DocumentSymbol]) {
    let mut entries = vec![];
    flatten(symbols, 0, &mut entries);
    let text = view.document();
    let rows: Vec<SymbolRow> = entries
        .into_iter()
        .map(|(depth, symbol)| SymbolRow {
            depth,
            kind: symbol.kind,
            name: symbol.name.clone(),
            offset: text::offset(text.text(), symbol.selection_range.start),
        })
        .collect();
    drop(text);
    show_symbols(view, &rows);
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
        crate::host::state().location_sheet.symbols.replace(Some(menu));
        return;
    }
    let cursor = view.selectedRange().location;
    let at = super::hover::rect_of(view, cursor..cursor + 1).map_or(NSPoint::new(0.0, 0.0), |r| {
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

struct Entry {
    path: PathBuf,
    range: LspRange,
    title: String,
}

pub(crate) struct SheetIvars {
    /// The window it shows over, by its id.
    window: WorkspaceId,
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

    unsafe impl NSTableViewDataSource for LocationSheet {
        #[unsafe(method(numberOfRowsInTableView:))]
        fn rows(&self, _table: &NSTableView) -> isize {
            guarded(0, || isize::try_from(self.ivars().entries.borrow().len()).unwrap_or(0))
        }
    }

    unsafe impl NSTableViewDelegate for LocationSheet {
        #[unsafe(method_id(tableView:viewForTableColumn:row:))]
        fn view_for(&self, _table: &NSTableView, _column: Option<&NSTableColumn>, row: isize) -> Option<Retained<NSView>> {
            guarded(None, || {
                let entries = self.ivars().entries.borrow();
                let entry = entries.get(usize::try_from(row).ok()?)?;
                let field = label(self.mtm(), &entry.title);
                field.setFont(Some(&crate::host::code_font(12.0)));
                field.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
                Some(field.into_super().into_super())
            })
        }
    }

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

/// The sheet of locations on view.
#[derive(Default)]
pub(crate) struct LocationSheets {
    sheet: RefCell<Option<Retained<LocationSheet>>>,
    /// The last menu of symbols, which the self-test reads instead of tracking it.
    #[cfg(feature = "selftest")]
    symbols: RefCell<Option<Retained<NSMenu>>>,
}

fn with_sheet<R>(f: impl FnOnce(&RefCell<Option<Retained<LocationSheet>>>) -> R) -> R {
    f(&crate::host::state().location_sheet.sheet)
}

/// The line `line` of `path`, from `files`, which holds the texts of the open editors; another file is read once,
/// when `read` allows it.
fn line_text(path: &Path, line: u32, files: &mut HashMap<PathBuf, Option<String>>, read: bool) -> String {
    let text = files
        .entry(path.to_path_buf())
        .or_insert_with(|| read.then(|| std::fs::read_to_string(path).ok()).flatten());
    text.as_deref()
        .and_then(|t| t.lines().nth(usize::try_from(line).unwrap_or(usize::MAX)))
        .map(|l| l.trim().chars().take(140).collect())
        .unwrap_or_default()
}

/// The rows of the sheet for `locations`, each with its line's text; files no editor shows are read when `read`
/// allows it, so only off the main thread.
fn entries(
    root: &Path,
    locations: Vec<Location>,
    mut files: HashMap<PathBuf, Option<String>>,
    read: bool,
) -> Vec<Entry> {
    locations
        .into_iter()
        .filter_map(|location| {
            let path = ide_lsp::uri::to_path(&location.uri)?;
            let shown = path.strip_prefix(root).unwrap_or(&path).display().to_string();
            let line = location.range.start.line;
            let title = format!("{shown}:{}   {}", line + 1, line_text(&path, line, &mut files, read));
            Some(Entry {
                path,
                range: location.range,
                title,
            })
        })
        .collect()
}

/// Lists `locations` in a sheet of `view`'s window; Return or a double click goes to one. The lines of files no
/// editor shows are read on the disk lane first.
fn list(view: &dyn Editor, title: &str, mut locations: Vec<Location>) {
    if view.workspace_id().is_none() {
        return;
    }
    let root = view.project_root().unwrap_or_default();
    locations.sort_by(|a, b| {
        (a.uri.as_str(), a.range.start.line, a.range.start.character).cmp(&(
            b.uri.as_str(),
            b.range.start.line,
            b.range.start.character,
        ))
    });

    let wanted: HashSet<PathBuf> = locations.iter().filter_map(|l| ide_lsp::uri::to_path(&l.uri)).collect();
    let mut open = HashMap::new();
    for editor in editor::all_editors() {
        let document = editor.document();
        if let Some(path) = document.path()
            && wanted.contains(path)
            && !open.contains_key(path)
        {
            open.insert(path.to_path_buf(), Some(document.text().to_string()));
        }
    }
    let serial = view.lsp().borrow().serial;
    let shown_title = title.to_string();
    let read = {
        let (root, locations, open) = (root.clone(), locations.clone(), open.clone());
        move || entries(&root, locations, open, true)
    };
    let queued = ide_core::lane::DISK.ask(read, move |found| {
        main_soon(move || {
            if let (Some(view), Some(found)) = (editor::find_editor(serial), found) {
                show_sheet(&*view, &shown_title, found);
            }
        });
    });
    if queued.is_err() {
        show_sheet(view, title, entries(&root, locations, open, false));
    }
}

fn show_sheet(view: &dyn Editor, title: &str, entries: Vec<Entry>) {
    let (Some(id), Some(window)) = (view.workspace_id(), view.window()) else {
        return;
    };
    let mtm = view.mtm();
    let sheet = LocationSheet::alloc(mtm).set_ivars(SheetIvars {
        window: id,
        entries: RefCell::new(entries),
        sheet: RefCell::new(None),
        table: RefCell::new(None),
    });
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let sheet: Retained<LocationSheet> = unsafe { msg_send![super(sheet), init] };
    let panel = sheet.build(mtm, title);
    with_sheet(|cell| *cell.borrow_mut() = Some(sheet.clone()));
    window.beginSheet_completionHandler(&panel, None);
    if let Some(table) = sheet.ivars().table.borrow().as_ref() {
        panel.makeFirstResponder(Some(table));
    }
}

impl LocationSheet {
    fn build(&self, mtm: MainThreadMarker, title: &str) -> Retained<NSPanel> {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(640.0, 360.0)),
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
        // SAFETY: The table holds its data source, delegate and target weakly; the thread-local keeps the sheet
        // alive, and the double action is a method of this object that takes the sender.
        unsafe {
            table.setDataSource(Some(ProtocolObject::from_ref(self)));
            table.setDelegate(Some(ProtocolObject::from_ref(self)));
            table.setTarget(Some(self));
            table.setDoubleAction(Some(sel!(ideOpenLocation:)));
        }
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
        with_sheet(|cell| cell.borrow_mut().take());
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
