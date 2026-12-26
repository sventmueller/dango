//! Open Quickly (⌘P): a panel over the window that finds files of the folder by a few typed letters, with `:12`
//! after them at that line, or with a `#` before them the project's symbols, which the language servers search (E85).

use std::cell::RefCell;
use std::path::PathBuf;

use ide_project::Hit;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, ProtocolObject, Sel};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSControl, NSControlTextEditingDelegate, NSFont, NSFontWeightSemibold,
    NSForegroundColorAttributeName, NSPanel, NSScrollView, NSSearchField, NSSearchFieldDelegate, NSTableColumn,
    NSTableView, NSTableViewStyle, NSTextField, NSTextFieldDelegate, NSTextView, NSView, NSWindowDelegate,
    NSWindowStyleMask,
};
use objc2_foundation::{NSMutableAttributedString, NSNotification, NSObjectProtocol, NSPoint, NSRange, NSRect, NSSize};
use splat_i18n::{t, tf};

use super::WindowController;
use crate::util::{
    activate, auto_layout, constant, fixed_size, guarded, label, main_after, main_soon, ns, pin_sides, set_action,
    set_double_action,
};
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::ui_size::{self, scaled};
use ide_ui_common::{paint, scale};
#[cfg(feature = "selftest")]
mod selftest_probe;
mod turns;

const WIDTH: f64 = 620.0;
const HEIGHT: f64 = 380.0;
const RESULTS: usize = 60;
/// How often a symbol search that found nothing asks again while a server still indexes.
const RETRY: std::time::Duration = std::time::Duration::from_secs(1);

/// What the list shows.
enum Rows {
    Files(Vec<Hit>),
    Symbols(Vec<ide_ui_lsp::FoundSymbol>),
}

impl Rows {
    fn len(&self) -> usize {
        match self {
            Rows::Files(hits) => hits.len(),
            Rows::Symbols(symbols) => symbols.len(),
        }
    }
}

/// The query after the `#` that asks for symbols, or `None` for a file query.
fn symbol_query(query: &str) -> Option<&str> {
    query.strip_prefix('#')
}

/// A file query without the line it names at its end, as in `main.rs:12` or `main.rs:12:5`, and that line from 1.
fn line_query(query: &str) -> (&str, Option<usize>) {
    let number = |s: &str| (!s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())).then(|| s.parse::<usize>().ok());
    let (rest, last) = match query.rsplit_once(':') {
        Some((rest, last)) if number(last).is_some() => (rest, last),
        _ => return (query, None),
    };
    let (file, line) = match rest.rsplit_once(':') {
        Some((file, line)) if number(line).is_some() => (file, line),
        _ => (rest, last),
    };
    (file, number(line).flatten().filter(|line| *line > 0))
}

pub(crate) struct QuickIvars {
    controller: Weak<WindowController>,
    root: PathBuf,
    hits: RefCell<Rows>,
    status: RefCell<Option<Retained<NSTextField>>>,
    mode: RefCell<Option<Retained<NSTextField>>>,
    panel: RefCell<Option<Retained<NSPanel>>>,
    field: RefCell<Option<Retained<NSSearchField>>>,
    table: RefCell<Option<Retained<NSTableView>>>,
    turns: turns::Turns,
    prewarm: ide_project::prewarm::Prewarm,
    /// From the query typed last until its results show.
    searching: RefCell<Option<ide_core::signpost::Interval>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `QuickOpenPanel` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEQuickOpenPanel"]
    #[ivars = QuickIvars]
    pub(crate) struct QuickOpenPanel;

    unsafe impl NSObjectProtocol for QuickOpenPanel {}

    unsafe impl NSControlTextEditingDelegate for QuickOpenPanel {
        #[unsafe(method(control:textView:doCommandBySelector:))]
        fn do_command(&self, _control: &NSControl, _view: &NSTextView, command: Sel) -> bool {
            guarded(false, || self.command(command))
        }

        #[unsafe(method(controlTextDidChange:))]
        fn text_changed(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }
    }

    unsafe impl NSTextFieldDelegate for QuickOpenPanel {}

    unsafe impl NSSearchFieldDelegate for QuickOpenPanel {}

    unsafe impl NSWindowDelegate for QuickOpenPanel {
        #[unsafe(method(windowDidResignKey:))]
        fn resigned(&self, _notification: &NSNotification) {
            guarded((), || self.close());
        }
    }

    impl QuickOpenPanel {
        #[unsafe(method(ideOpenHit:))]
        fn open_hit(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.open_selected());
        }
    }
);

impl QuickOpenPanel {
    pub(crate) fn new(mtm: MainThreadMarker, controller: &WindowController, root: PathBuf) -> Retained<QuickOpenPanel> {
        let ivars = QuickIvars {
            controller: Weak::from(controller),
            root,
            hits: RefCell::new(Rows::Files(vec![])),
            status: RefCell::new(None),
            mode: RefCell::new(None),
            panel: RefCell::new(None),
            field: RefCell::new(None),
            table: RefCell::new(None),
            turns: turns::Turns::default(),
            prewarm: ide_project::prewarm::Prewarm::default(),
            searching: RefCell::new(None),
        };
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(QuickOpenPanel::alloc(mtm).set_ivars(ivars)), init] }
    }

    /// Shows the panel over `parent`, with `query` in the field and the field focused.
    pub(crate) fn show(&self, parent: &objc2_app_kit::NSWindow, query: &str) {
        let mtm = self.mtm();
        if self.ivars().panel.borrow().is_none() {
            self.build(mtm);
        }
        let Some(panel) = self.ivars().panel.borrow().clone() else {
            return;
        };
        let frame = parent.frame();
        let size = NSSize::new(scaled(WIDTH), scaled(HEIGHT));
        panel.setContentSize(size);
        let mut origin = NSPoint::new(
            frame.origin.x + (frame.size.width - size.width) / 2.0,
            frame.origin.y + frame.size.height - size.height - 90.0,
        );
        if let Some(screen) = parent.screen() {
            let visible = screen.visibleFrame();
            let last = visible.origin.x + visible.size.width - size.width;
            origin.x = origin.x.min(last).max(visible.origin.x);
            origin.y = origin.y.max(visible.origin.y);
        }
        panel.setFrameOrigin(origin);
        if let Some(field) = self.ivars().field.borrow().as_ref() {
            field.setStringValue(&ns(query));
        }
        *self.ivars().hits.borrow_mut() = Rows::Files(vec![]);
        self.set_status(None);
        self.reload();
        // SAFETY: The parent keeps a weak reference to the panel, which the ivars own and `close` detaches.
        unsafe { parent.addChildWindow_ordered(&panel, objc2_app_kit::NSWindowOrderingMode::Above) };
        panel.makeKeyAndOrderFront(None);
        if let Some(field) = self.ivars().field.borrow().as_ref() {
            panel.makeFirstResponder(Some(field));
            if let Some(editor) = field.currentEditor() {
                editor.setSelectedRange(NSRange::new(query.encode_utf16().count(), 0));
            }
        }
        self.edited();
    }

    fn build(&self, mtm: MainThreadMarker) {
        let panel = NSPanel::initWithContentRect_styleMask_backing_defer(
            NSPanel::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(WIDTH, HEIGHT)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::FullSizeContentView,
            NSBackingStoreType::Buffered,
            false,
        );
        panel.setTitlebarAppearsTransparent(true);
        panel.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
        panel.setTitle(&ns(t("Schnell öffnen")));
        panel.setAutorecalculatesKeyViewLoop(true);
        panel.setMovable(false);
        // SAFETY: Switching it off keeps AppKit from releasing the panel behind Rust's back; the ivars own it.
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setDelegate(Some(ProtocolObject::from_ref(self)));
        let field = NSSearchField::new(mtm);
        field.setPlaceholderString(Some(&ns(t("Datei suchen"))));
        field.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::FIELD_LARGE)));
        // SAFETY: The field holds its delegate weakly; the window controller keeps this object alive.
        unsafe { field.setDelegate(Some(ProtocolObject::from_ref(self))) };
        let table = NSTableView::new(mtm);
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("hit"));
        table.addTableColumn(&column);
        table.setHeaderView(None);
        table.setStyle(NSTableViewStyle::Inset);
        table.setRowHeight(34.0);
        table.setAccessibilityLabel(Some(&ns(t("Gefundene Dateien"))));
        TableSource::attach(&table, self, hit_rows());
        set_action(&table, self, sel!(ideOpenHit:));
        set_double_action(&table, self, sel!(ideOpenHit:));
        let scroll = NSScrollView::new(mtm);
        scroll.setDocumentView(Some(&table));
        scroll.setHasVerticalScroller(true);
        scroll.setDrawsBackground(false);
        let status = label(mtm, "");
        status.setTextColor(Some(&paint::text_muted()));
        status.setHidden(true);
        let mode = label(mtm, t("Dateien"));
        mode.setFont(Some(&NSFont::systemFontOfSize_weight(
            ide_ui_common::style::SMALL,
            constant!(NSFontWeightSemibold),
        )));
        mode.setTextColor(Some(&paint::text_muted()));
        let Some(content) = panel.contentView() else { return };
        content.addSubview(&field);
        content.addSubview(&scroll);
        content.addSubview(&status);
        content.addSubview(&mode);
        auto_layout(&[&status, &mode]);
        activate([
            mode.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), 18.0),
            mode.bottomAnchor()
                .constraintEqualToAnchor_constant(&field.topAnchor(), -4.0),
            status.centerXAnchor().constraintEqualToAnchor(&content.centerXAnchor()),
            status
                .topAnchor()
                .constraintEqualToAnchor_constant(&field.bottomAnchor(), 24.0),
        ]);
        pin_sides(&field, &content, 14.0);
        pin_sides(&scroll, &content, 0.0);
        activate([
            field
                .topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 30.0),
            scroll
                .topAnchor()
                .constraintEqualToAnchor_constant(&field.bottomAnchor(), 10.0),
            scroll.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        ]);
        scale::follow(&content);
        *self.ivars().panel.borrow_mut() = Some(panel);
        *self.ivars().status.borrow_mut() = Some(status);
        *self.ivars().mode.borrow_mut() = Some(mode);
        *self.ivars().field.borrow_mut() = Some(field);
        *self.ivars().table.borrow_mut() = Some(table);
    }

    /// The field holds another query.
    fn edited(&self) {
        self.ivars().turns.forget();
        self.ask();
    }

    fn ask(&self) {
        let query = self
            .ivars()
            .field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let Some(controller) = self.ivars().controller.load() else {
            return;
        };
        let asked = self.ivars().turns.ask();
        *self.ivars().searching.borrow_mut() = ide_core::signpost::begin(ide_core::signpost::name!("quick-open"));
        let root = self.ivars().root.clone();
        let symbols = symbol_query(&query).map(str::to_string);
        self.show_mode(symbols.is_some());
        let Some(symbols) = symbols else {
            if !query.trim().is_empty() && self.ivars().hits.borrow().len() == 0 {
                self.set_status(Some(t("Wird gesucht …")));
            }
            controller
                .folder()
                .query_files(line_query(&query).0, RESULTS, move |hits| {
                    main_soon(move || super::registry::quick_open_answered(&root, asked, hits));
                });
            return;
        };
        let this = Weak::from(self);
        let active = active_file(&controller);
        ide_ui_lsp::search_symbols(
            controller.context().lsp(),
            &root,
            &symbols,
            active.as_deref(),
            move |answer| {
                if let Some(this) = this.load() {
                    this.symbols_answered(asked, answer);
                }
            },
        );
    }

    /// Shows `hits`, the answer to query number `asked`, unless a newer one was sent since.
    pub(crate) fn answered(&self, asked: u64, hits: Vec<Hit>) {
        if !self.ivars().turns.is_current(asked) {
            return;
        }
        let query = self
            .ivars()
            .field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let status = (hits.is_empty() && !query.trim().is_empty()).then(|| t("Keine Dateien gefunden"));
        self.show_answer(Rows::Files(hits), status);
    }

    /// Shows `rows`, the answer to the query sent last, or `status`; a Return that waited for them opens the first.
    fn show_answer(&self, rows: Rows, status: Option<&str>) {
        let any = rows.len() > 0;
        *self.ivars().hits.borrow_mut() = rows;
        self.set_status(status);
        self.reload();
        if self.ivars().turns.answered(any) {
            self.open_selected();
        }
    }

    /// Asks again shortly, unless the user typed on or closed the panel by then.
    fn ask_again(&self, asked: u64) {
        let Some(controller) = self.ivars().controller.load() else {
            return;
        };
        let (back, window) = (controller.context().back(), controller.id());
        main_after(RETRY, move || {
            back.with(|cx| {
                let controller = cx.windows().get(window.get());
                if let Some(panel) = controller.and_then(|controller| controller.folder().quick_open_panel())
                    && panel.ivars().turns.is_current(asked)
                {
                    panel.ask();
                }
            });
        });
    }

    /// Names what the panel searches, in the label above the field, the field's placeholder and the list.
    fn show_mode(&self, symbols: bool) {
        let (mode, prompt, list) = if symbols {
            (
                t("Symbole im Projekt"),
                t("Symbol im Projekt suchen"),
                t("Gefundene Symbole"),
            )
        } else {
            (t("Dateien"), t("Datei suchen"), t("Gefundene Dateien"))
        };
        if let Some(label) = self.ivars().mode.borrow().as_ref() {
            label.setStringValue(&ns(mode));
        }
        if let Some(field) = self.ivars().field.borrow().as_ref() {
            field.setPlaceholderString(Some(&ns(prompt)));
            field.setAccessibilityLabel(Some(&ns(prompt)));
        }
        if let Some(table) = self.ivars().table.borrow().as_ref() {
            table.setAccessibilityLabel(Some(&ns(list)));
        }
    }

    /// Shows the symbols found for query number `asked`; while nothing is found and a server still indexes, the list
    /// says so and asks again shortly.
    fn symbols_answered(&self, asked: u64, answer: ide_ui_lsp::SymbolAnswer) {
        if !self.ivars().turns.is_current(asked) {
            return;
        }
        let query = self
            .ivars()
            .field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string())
            .unwrap_or_default();
        let typed = symbol_query(&query).is_some_and(|q| !q.trim().is_empty());
        let status = if answer.untrusted {
            Some(t("Sprachserver aus: Ordner nicht vertraut"))
        } else if !answer.symbols.is_empty() || !typed {
            None
        } else if answer.indexing {
            Some(t("Wird indexiert …"))
        } else {
            Some(t("Nichts gefunden"))
        };
        let open = self.ivars().panel.borrow().as_ref().is_some_and(|p| p.isVisible());
        if answer.indexing && answer.symbols.is_empty() && typed && open {
            self.ask_again(asked);
        }
        self.show_answer(Rows::Symbols(answer.symbols), status);
    }

    fn set_status(&self, text: Option<&str>) {
        if let Some(status) = self.ivars().status.borrow().as_ref() {
            status.setStringValue(&ns(text.unwrap_or("")));
            status.setHidden(text.is_none());
        }
    }

    pub(crate) fn root(&self) -> &std::path::Path {
        &self.ivars().root
    }

    fn reload(&self) {
        if let Some(table) = self.ivars().table.borrow().as_ref() {
            table.reloadData();
            if self.ivars().hits.borrow().len() > 0 {
                table.selectRowIndexes_byExtendingSelection(&objc2_foundation::NSIndexSet::indexSetWithIndex(0), false);
            }
        }
        // Row 0 selected again after new hits changes no selection, so AppKit says nothing.
        self.prewarm_selected();
        drop(self.ivars().searching.borrow_mut().take());
    }

    fn command(&self, command: Sel) -> bool {
        let Some(table) = self.ivars().table.borrow().clone() else {
            return false;
        };
        let count = isize::try_from(self.ivars().hits.borrow().len()).unwrap_or(0);
        let selected = table.selectedRow();
        let select = |row: isize| {
            if (0..count).contains(&row) {
                let index = objc2_foundation::NSIndexSet::indexSetWithIndex(usize::try_from(row).unwrap_or(0));
                table.selectRowIndexes_byExtendingSelection(&index, false);
                table.scrollRowToVisible(row);
            }
        };
        if command == sel!(moveDown:) {
            self.ivars().turns.forget();
            select(selected + 1);
        } else if command == sel!(moveUp:) {
            self.ivars().turns.forget();
            select(selected - 1);
        } else if command == sel!(insertNewline:) {
            if self.ivars().turns.returned() {
                self.open_selected();
            }
        } else if command == sel!(cancelOperation:) {
            self.close();
        } else {
            return false;
        }
        true
    }

    /// Reads the file of the selected row ahead, so that opening it takes no wait on the disk.
    fn prewarm_selected(&self) {
        let row = self.ivars().table.borrow().as_ref().map_or(-1, |t| t.selectedRow());
        let Ok(row) = usize::try_from(row) else { return };
        let path = match &*self.ivars().hits.borrow() {
            Rows::Files(hits) => hits.get(row).map(|hit| self.ivars().root.join(&hit.path)),
            Rows::Symbols(symbols) => symbols.get(row).map(|symbol| symbol.path.clone()),
        };
        if let Some(path) = path {
            self.ivars().prewarm.file(&path);
        }
    }

    fn open_selected(&self) {
        let row = self.ivars().table.borrow().as_ref().map_or(-1, |t| t.selectedRow());
        let Ok(row) = usize::try_from(row) else { return };
        let (hit, symbol) = match &*self.ivars().hits.borrow() {
            Rows::Files(hits) => (hits.get(row).cloned(), None),
            Rows::Symbols(symbols) => (None, symbols.get(row).cloned()),
        };
        let query = self
            .ivars()
            .field
            .borrow()
            .as_ref()
            .map(|f| f.stringValue().to_string());
        let line = query.as_deref().and_then(|query| line_query(query).1);
        self.close();
        if let Some(symbol) = symbol {
            ide_ui_lsp::open_symbol(&self.ivars().root, &symbol);
        } else if let (Some(hit), Some(controller)) = (hit, self.ivars().controller.load()) {
            let path = self.ivars().root.join(&hit.path);
            match line {
                Some(line) => crate::window::reveal_line_in(&controller, &path, line - 1),
                None => controller.tabs().open_file(&path),
            }
        }
    }

    pub(super) fn close(&self) {
        self.ivars().turns.end();
        if let Some(panel) = self.ivars().panel.borrow().as_ref() {
            if let Some(parent) = panel.parentWindow() {
                parent.removeChildWindow(panel);
            }
            panel.orderOut(None);
        }
        if let Some(controller) = self.ivars().controller.load() {
            ide_ui_lsp::end_symbol_search(controller.context().lsp(), &self.ivars().root);
        }
    }
}

pub(crate) fn active_file(controller: &WindowController) -> Option<PathBuf> {
    let document = controller.tabs().current()?.focused()?;
    matches!(document.kind, super::TabKind::Editor)
        .then(|| document.key().map(PathBuf::from))
        .flatten()
}

/// A symbol: the kind's symbol, the name with what contains it, and below them its file and line.
/// The rows of the panel's list: the files or symbols found, best first.
fn hit_rows() -> TableRows<QuickOpenPanel> {
    TableRows::new(
        |panel: &QuickOpenPanel, _| panel.ivars().hits.borrow().len(),
        |panel, _, _, row| match &*panel.ivars().hits.borrow() {
            Rows::Files(hits) => Some(hit_view(panel.mtm(), hits.get(row)?)),
            Rows::Symbols(symbols) => Some(symbol_view(panel.mtm(), symbols.get(row)?, &panel.ivars().root)),
        },
    )
    .on_selection(QuickOpenPanel::prewarm_selected)
}

fn symbol_view(mtm: MainThreadMarker, found: &ide_ui_lsp::FoundSymbol, root: &std::path::Path) -> Retained<NSView> {
    let symbol = &found.symbol;
    let mut title = symbol.name.clone();
    if let Some(container) = symbol.container.as_deref().filter(|c| !c.is_empty()) {
        title.push_str("  ");
        title.push_str(container);
    }
    let name = label(mtm, &title);
    name.setFont(Some(&NSFont::systemFontOfSize_weight(
        ide_ui_common::style::HEADING,
        constant!(NSFontWeightSemibold),
    )));
    name.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingTail);
    let path = found.path.strip_prefix(root).unwrap_or(&found.path);
    let mut place = match symbol.range {
        Some(range) => format!("{}:{}", path.display(), range.start.line + 1),
        None => path.display().to_string(),
    };
    if found.dependency {
        place = tf("Abhängigkeit · {}", &[&place]);
    }
    let place = label(mtm, &place);
    place.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    place.setTextColor(Some(&paint::text_muted()));
    place.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingHead);
    let icon = objc2_app_kit::NSImageView::new(mtm);
    ui_size::follow_symbol_image(&icon, ide_ui_lsp::kind_symbol(symbol.kind), "");
    icon.setContentTintColor(Some(&paint::text_muted()));
    icon.setAccessibilityElement(false);
    let cell = NSView::new(mtm);
    for view in [&*icon as &NSView, &name, &place] {
        cell.addSubview(view);
        view.setTranslatesAutoresizingMaskIntoConstraints(false);
    }
    fixed_size(&icon, 16.0, 16.0);
    activate([
        icon.leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 6.0),
        icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        name.leadingAnchor()
            .constraintEqualToAnchor_constant(&icon.trailingAnchor(), 6.0),
        name.trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -6.0),
        name.topAnchor()
            .constraintEqualToAnchor_constant(&cell.topAnchor(), 1.0),
        place.leadingAnchor().constraintEqualToAnchor(&name.leadingAnchor()),
        place
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -6.0),
        place.topAnchor().constraintEqualToAnchor(&name.bottomAnchor()),
    ]);
    scale::follow(&cell);
    cell
}

/// The relative path with the file name first and the matched letters in the accent colour.
fn hit_view(mtm: MainThreadMarker, hit: &Hit) -> Retained<NSView> {
    let text = NSMutableAttributedString::initWithString(NSMutableAttributedString::alloc(), &ns(&hit.path));
    let key = constant!(NSForegroundColorAttributeName);
    for range in &hit.ranges {
        // SAFETY: The attribute name is AppKit's foreground colour key and the value a colour.
        unsafe {
            text.addAttribute_value_range(
                key,
                &paint::accent(),
                NSRange::new(range.start, range.end - range.start),
            );
        }
    }
    let label = NSTextField::labelWithAttributedString(&text, mtm);
    label.setFont(Some(&NSFont::systemFontOfSize_weight(
        ide_ui_common::style::HEADING,
        constant!(NSFontWeightSemibold),
    )));
    label.setLineBreakMode(objc2_app_kit::NSLineBreakMode::ByTruncatingHead);
    let path = std::path::Path::new(&hit.path);
    let icon = crate::file_icon::image_view(mtm, path, false);
    crate::file_icon::show_scaled(&icon, path, false, scaled(1.0));
    let cell = NSView::new(mtm);
    cell.addSubview(&icon);
    cell.addSubview(&label);
    auto_layout(&[&icon, &label]);
    fixed_size(&icon, 16.0, 16.0);
    activate([
        icon.leadingAnchor()
            .constraintEqualToAnchor_constant(&cell.leadingAnchor(), 6.0),
        icon.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
        label
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&icon.trailingAnchor(), 6.0),
        label
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&cell.trailingAnchor(), -6.0),
        label.centerYAnchor().constraintEqualToAnchor(&cell.centerYAnchor()),
    ]);
    scale::follow(&cell);
    cell
}

#[cfg(test)]
mod tests {
    use super::{line_query, symbol_query};

    #[test]
    fn a_leading_hash_asks_for_symbols() {
        assert_eq!(symbol_query("#Model"), Some("Model"));
        assert_eq!(symbol_query("#"), Some(""));
        assert_eq!(symbol_query("main.rs"), None);
        assert_eq!(symbol_query("a#b"), None);
    }

    #[test]
    fn a_line_after_the_file_is_where_it_opens() {
        assert_eq!(line_query("main.rs:12"), ("main.rs", Some(12)));
        assert_eq!(line_query("src/main.rs:12:5"), ("src/main.rs", Some(12)));
        assert_eq!(line_query("main.rs:"), ("main.rs:", None));
        assert_eq!(line_query("main.rs:0"), ("main.rs", None));
        assert_eq!(line_query("main.rs"), ("main.rs", None));
        assert_eq!(line_query("C:x"), ("C:x", None));
    }
}
