//! The window's views: which part, how much of the app is released, the search, the list and a line on where it stands.

use ide_mac_sources::wire::MessageApp;
use ide_ui_common::build;
use ide_ui_common::source::{TableRows, TableSource};
use ide_ui_common::util::{label, ns, pin_inset, set_action, set_title_element};
use ide_ui_common::{paint, style, ui_size};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSBorderType, NSLayoutConstraintOrientation, NSPopUpButton, NSScrollView,
    NSSearchField, NSSegmentSwitchTracking, NSSegmentedControl, NSStackView, NSTableColumn, NSTableView, NSTextField,
    NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::model::Extent;
use super::{Chooser, Part, cells, search_field};

const WIDTH: f64 = 620.0;
const HEIGHT: f64 = 560.0;
const MARGIN: f64 = 20.0;
const ROW: f64 = 24.0;

/// A column: its identifier, its title and its width.
type Column = (&'static str, &'static str, f64);

const CHATS: [Column; 3] = [
    ("chat", "Chat", 270.0),
    ("address", "Nummer", 150.0),
    ("last", "Letzte Nachricht", 140.0),
];
const QUERIES: [Column; 4] = [
    ("at", "Zeit", 140.0),
    ("by", "Wer", 90.0),
    ("what", "Abfrage", 230.0),
    ("count", "Ergebnis", 90.0),
];

pub(super) struct Views {
    pub(super) window: Retained<NSWindow>,
    pub(super) parts: Retained<NSSegmentedControl>,
    /// The part with the chats of an app.
    pub(super) chats: Retained<NSStackView>,
    pub(super) extent: Retained<NSPopUpButton>,
    pub(super) search: Retained<NSSearchField>,
    pub(super) table: Retained<NSTableView>,
    /// The part with the log.
    pub(super) log: Retained<NSStackView>,
    pub(super) queries: Retained<NSTableView>,
    status: Retained<NSTextField>,
}

impl Views {
    pub(super) fn new(chooser: &Chooser) -> Views {
        let mtm = chooser.mtm();
        let parts = parts(chooser);
        let extent = extent(chooser);
        let reads = label(mtm, t("Die Zentrale liest:"));
        set_title_element(&extent, &reads);
        let search = search_field(chooser);
        let (table, list) = list(mtm, &CHATS, t("Chats"));
        let rows = TableRows::new(
            |me: &Chooser, _| me.rows(),
            |me, _, column, row| cells::chat(me, &column?.identifier().to_string(), row),
        );
        TableSource::attach(&table, chooser, rows);
        let line = build::row(mtm, style::space::S, &[&reads, &extent]);
        let hint = note(
            mtm,
            t(
                "Was die Zentrale liest, geht an den Anbieter ihres KI-Modells, auch die Nachrichten der anderen. Mit einem lokalen Modell bleibt es auf diesem Mac.",
            ),
        );
        let chats = build::column(mtm, style::space::M, &[]);
        chats.addArrangedSubview(&line);
        for view in [&*hint as &NSView, &search, &list] {
            build::add_full_width(&chats, view);
        }
        let (queries, log_list) = self::list(mtm, &QUERIES, t("Protokoll"));
        let rows = TableRows::new(
            |me: &Chooser, _| me.asked(),
            |me, _, column, row| cells::query(me, &column?.identifier().to_string(), row),
        );
        TableSource::attach(&queries, chooser, rows);
        let log = build::column(mtm, style::space::M, &[]);
        let hint = note(
            mtm,
            t(
                "Jede Abfrage steht hier, bevor eine Antwort hinausgeht. Suchtexte und Chats sind nur für dieses Programm lesbar.",
            ),
        );
        for view in [&*hint as &NSView, &log_list] {
            build::add_full_width(&log, view);
        }
        let status = note(mtm, "");
        let body = build::column(mtm, style::space::L, &[]);
        body.addArrangedSubview(&parts);
        for view in [&*chats as &NSView, &log, &status] {
            build::add_full_width(&body, view);
        }
        parts
            .centerXAnchor()
            .constraintEqualToAnchor(&body.centerXAnchor())
            .setActive(true);
        let window = window(mtm, &body);
        window.setInitialFirstResponder(Some(&search));
        Views {
            window,
            parts,
            chats,
            extent,
            search,
            table,
            log,
            queries,
            status,
        }
    }

    pub(super) fn set_status(&self, text: &str) {
        self.status.setStringValue(&ns(text));
    }
}

fn window(mtm: MainThreadMarker, body: &NSView) -> Retained<NSWindow> {
    let size = NSSize::new(ui_size::scaled(WIDTH), ui_size::scaled(HEIGHT));
    // SAFETY: NSWindow's designated initializer on a newly allocated window.
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), size),
            NSWindowStyleMask::Titled
                | NSWindowStyleMask::Closable
                | NSWindowStyleMask::Miniaturizable
                | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    // SAFETY: Switching it off keeps AppKit from releasing the window behind Rust's back; the chooser owns it.
    unsafe { window.setReleasedWhenClosed(false) };
    window.setTitle(&ns(t("Chats für die Zentrale")));
    window.setContentMinSize(NSSize::new(ui_size::scaled(480.0), ui_size::scaled(400.0)));
    let content = NSView::new(mtm);
    content.addSubview(body);
    pin_inset(body, &content, build::even_insets(MARGIN));
    window.setContentView(Some(&content));
    window
}

fn parts(chooser: &Chooser) -> Retained<NSSegmentedControl> {
    let titles = Part::EACH.map(|part| {
        ns(match part {
            Part::Chats(MessageApp::IMessage) => t("Nachrichten"),
            Part::Chats(MessageApp::WhatsApp) => "WhatsApp",
            Part::Log => t("Protokoll"),
        })
    });
    // SAFETY: The action takes the sender alone, and the chooser outlives the control.
    unsafe {
        NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
            &NSArray::from_retained_slice(&titles),
            NSSegmentSwitchTracking::SelectOne,
            Some(chooser),
            Some(sel!(ideSourcesPart:)),
            chooser.mtm(),
        )
    }
}

fn extent(chooser: &Chooser) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::new(chooser.mtm());
    for extent in Extent::EACH {
        popup.addItemWithTitle(&ns(match extent {
            Extent::Nothing => t("Keinen Chat"),
            Extent::Only => t("Nur ausgewählte Chats"),
            Extent::All => t("Alle Chats, auch künftige"),
        }));
    }
    set_action(&popup, chooser, sel!(ideSourcesExtent:));
    popup
}

fn list(mtm: MainThreadMarker, columns: &[Column], name: &str) -> (Retained<NSTableView>, Retained<NSScrollView>) {
    let table = NSTableView::new(mtm);
    for (id, title, width) in columns {
        let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns(id));
        column.setTitle(&ns(t(title)));
        column.setWidth(ui_size::scaled(*width));
        table.addTableColumn(&column);
    }
    table.setUsesAlternatingRowBackgroundColors(true);
    table.setAccessibilityLabel(Some(&ns(name)));
    ui_size::follow_rows(&table, ROW);
    let scroll = NSScrollView::new(mtm);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    scroll.setBorderType(NSBorderType::BezelBorder);
    scroll.setDocumentView(Some(&table));
    scroll.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
    (table, scroll)
}

fn note(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let note = build::wrapping(mtm, text);
    note.setFont(Some(&style::small()));
    note.setTextColor(Some(&paint::text_muted()));
    note
}
