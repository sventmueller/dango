//! Builds the views of the debug panel and the inspector and puts them into the window: the controls in the panel's
//! title row, the start row with its configurations, the list of sessions and breakpoints, the note of a folder not
//! trusted, and the inspector's list with the field for a new watch expression.

use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSControlSize, NSEvent, NSLayoutAttribute, NSLayoutConstraint,
    NSLayoutConstraintOrientation, NSOutlineView, NSPopUpButton, NSScrollView, NSStackView, NSStackViewDistribution,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};
use splat_i18n::t;

use super::host::State;
use super::model::Command;
use super::panel::DebugPanel;
use super::there::Place;
use super::ui::{InspectorUi, Ui, control_look, key_symbols, shortcut_of};
use ide_ui_common::paint;
use ide_ui_common::style::{BODY, small_system, space};
use ide_ui_common::ui_size;
use ide_ui_common::util::{activate, auto_layout, ns, pin_edges, pin_sides, set_action};
use ide_ui_common::{
    workbench::{Inspector, Panels},
    workspace_host::Workspace,
};

/// How far the panel's content keeps from the sidebar's edges: as far as the panel's title.
const MARGIN: f64 = 8.0;
/// How far AppKit's source list sets its disclosure triangles in past the panel's title.
const OUTDENT: f64 = 5.5;

/// Return and the keypad's Enter.
const RETURN_KEYS: [u16; 2] = [36, 76];
/// Delete and forward delete.
const DELETE_KEYS: [u16; 2] = [51, 117];

define_class!(
    // SAFETY: NSOutlineView has no subclassing requirements and `DebugOutlineView` does not implement Drop.
    /// Return shows a frame or opens a row, Delete removes a breakpoint or a watch expression.
    #[unsafe(super(NSOutlineView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEDebugOutlineView"]
    pub(crate) struct DebugOutlineView;

    unsafe impl NSObjectProtocol for DebugOutlineView {}

    impl DebugOutlineView {
        /// The disclosure triangle where the panel's title begins, not in the source list's margin; a row below a
        /// section has its triangle where the section has its own.
        /// AppKit makes no disclosure button, whose observers would keep it for good; the row's own chevron stands
        /// where it would be.
        #[unsafe(method(frameOfOutlineCellAtRow:))]
        fn no_outline_cell(&self, _row: isize) -> NSRect {
            NSRect::ZERO
        }

        #[unsafe(method(didAddRowView:forRow:))]
        fn did_add_row_view(&self, row_view: &objc2_app_kit::NSTableRowView, row: isize) {
            // SAFETY: The overridden method with arguments of its types, which objc2 checks in debug builds.
            let _: () = unsafe { msg_send![super(self), didAddRowView: row_view, forRow: row] };
            ide_ui_common::util::guarded((), || {
                // SAFETY: This class's own method, with its signature.
                let frame: NSRect = unsafe { msg_send![self, ideDisclosureFrameAtRow: row] };
                ide_ui_common::panel::chevron::place(self, row_view, frame);
            });
        }

        #[unsafe(method(ideDisclosureFrameAtRow:))]
        fn outline_cell_frame(&self, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfOutlineCellAtRow: row] };
            ide_ui_common::util::guarded(frame, || {
                let frame = ide_ui_common::panel::outdent(self, frame, OUTDENT, false);
                if self.levelForRow(row) > 0 {
                    self.toward_leading(frame, false)
                } else {
                    frame
                }
            })
        }

        /// The rows moved along with the triangles: a section's rows begin where its title does, and a note or a
        /// switch, which has no triangle, where the section's triangle does.
        #[unsafe(method(frameOfCellAtColumn:row:))]
        fn cell_frame(&self, column: isize, row: isize) -> NSRect {
            // SAFETY: The superclass's implementation, with this method's signature.
            let frame: NSRect = unsafe { msg_send![super(self), frameOfCellAtColumn: column, row: row] };
            if column != 0 {
                return frame;
            }
            ide_ui_common::util::guarded(frame, || {
                let frame = ide_ui_common::panel::outdent(self, frame, OUTDENT, true);
                if self.levelForRow(row) <= 0 {
                    frame
                } else if self.is_flush(row) {
                    self.flush_with_section(frame, row)
                } else {
                    self.toward_leading(frame, true)
                }
            })
        }

        #[unsafe(method(keyDown:))]
        fn key_down(&self, event: &NSEvent) {
            let handled = ide_ui_common::util::guarded(false, || {
                let Some(panel) = self.panel() else { return false };
                let code = event.keyCode();
                if RETURN_KEYS.contains(&code) {
                    panel.activate_in(self, self.selectedRow());
                    true
                } else if DELETE_KEYS.contains(&code) {
                    panel.delete_in(self, self.selectedRow())
                } else {
                    false
                }
            });
            if !handled {
                // SAFETY: The superclass's implementation, with this method's signature.
                let _: () = unsafe { msg_send![super(self), keyDown: event] };
            }
        }
    }
);

impl DebugOutlineView {
    fn new(mtm: MainThreadMarker, frame: NSRect) -> Retained<DebugOutlineView> {
        // SAFETY: NSOutlineView's designated initializer, called once on the newly allocated object.
        unsafe { msg_send![DebugOutlineView::alloc(mtm), initWithFrame: frame] }
    }

    fn panel(&self) -> Option<Retained<DebugPanel>> {
        // SAFETY: Only `outline` below makes this view, and it sets the panel as the data source.
        let source = unsafe { self.dataSource() }?;
        let object: Retained<AnyObject> = source.into();
        object.downcast::<DebugPanel>().ok()
    }

    /// Whether the row at `row` is a note or a switch right below a section.
    fn is_flush(&self, row: isize) -> bool {
        use super::lists::RowKey;
        use super::model::rows::Key;
        use super::model::variables::Row;
        let Some(item) = self.itemAtRow(row) else {
            return false;
        };
        matches!(
            super::lists::row_key(&item),
            Some(
                RowKey::Panel(Key::Empty(_) | Key::Filter(_) | Key::Breakpoint(..)) | RowKey::Inspector(Row::Empty(_))
            )
        )
    }

    /// `frame` moved one level toward the leading edge; a cell keeps its far edge.
    fn toward_leading(&self, frame: NSRect, cell: bool) -> NSRect {
        ide_ui_common::panel::outdent(self, frame, self.indentationPerLevel(), cell)
    }

    /// The cell at `row` beginning at the leading edge of its section's triangle.
    fn flush_with_section(&self, frame: NSRect, row: isize) -> NSRect {
        let Some(item) = self.itemAtRow(row) else {
            return frame;
        };
        // SAFETY: The item comes from this outline view, which knows it and its parent.
        let section = unsafe {
            self.parentForItem(Some(&item))
                .map(|parent| self.rowForItem(Some(&parent)))
        };
        let Some(section) = section.filter(|row| *row >= 0) else {
            return self.toward_leading(frame, true);
        };
        // SAFETY: This class's own method, with its signature.
        let chevron: NSRect = unsafe { msg_send![self, ideDisclosureFrameAtRow: section] };
        if chevron.size.width <= 0.0 {
            return self.toward_leading(frame, true);
        }
        let rtl = self.userInterfaceLayoutDirection() == objc2_app_kit::NSUserInterfaceLayoutDirection::RightToLeft;
        let (left, right) = if rtl {
            (frame.origin.x, chevron.origin.x + chevron.size.width)
        } else {
            (chevron.origin.x, frame.origin.x + frame.size.width)
        };
        NSRect::new(
            NSPoint::new(left, frame.origin.y),
            NSSize::new((right - left).max(0.0), frame.size.height),
        )
    }
}

impl DebugPanel {
    /// The debugger of `controller`'s window for the folder `root`, with what the project kept of debugging.
    pub(crate) fn attach(state: &State, controller: &Workspace, root: PathBuf) -> Retained<DebugPanel> {
        let mtm = controller.mtm();
        let panels = &state.panels;
        if let Some(old) = panels.of(*controller) {
            old.end_all();
        }
        panels.detach(*controller);
        let panel = DebugPanel::new(mtm, controller, root, panels.next_id());
        panels.insert(panel.id(), panel.clone());
        controller.set_panel_page(ide_ui_common::workbench::Panel::Debug, &panel.ui().page);
        controller.set_panel_accessory(ide_ui_common::workbench::Panel::Debug, &panel.ui().header);
        controller.set_inspector_content(&panel.ui().inspector.page);
        panel.refresh();
        panel
    }

    pub(crate) fn build_ui(&self, mtm: MainThreadMarker) -> Ui {
        views(mtm, self)
    }
}

fn views(mtm: MainThreadMarker, panel: &DebugPanel) -> Ui {
    let (header, controls) = header(mtm, panel);
    let page = NSView::new(mtm);
    let content = NSStackView::new(mtm);
    content.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    content.setAlignment(NSLayoutAttribute::Leading);
    content.setDistribution(NSStackViewDistribution::Fill);
    ui_size::follow_spacing(&content, space::S);
    content.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 0.0,
        left: 0.0,
        bottom: 0.0,
        right: 0.0,
    });
    page.addSubview(&content);
    pin_edges(&content, &page);
    let (start_row, configurations, start) = start_row(mtm, panel);
    let untrusted = untrusted(mtm, panel);
    let (list, outline) = outline(
        mtm,
        panel,
        t("Debug-Sitzungen und Haltepunkte"),
        Some(sel!(ideDebugDoubleClicked:)),
    );
    // The list is the first subview though it shows below the start row, so ⌘5 puts the focus there (E54).
    content.addArrangedSubview(&list);
    content.insertArrangedSubview_atIndex(&start_row, 0);
    content.insertArrangedSubview_atIndex(&untrusted, 1);
    for (view, inset) in [(&*list as &NSView, 0.0), (&untrusted, MARGIN), (&start_row, MARGIN)] {
        pin_sides(view, &content, inset);
        view.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Vertical);
    }
    list.setContentHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Vertical);
    untrusted.setHidden(true);
    Ui {
        page,
        header,
        controls,
        configurations,
        start,
        outline,
        untrusted,
        inspector: inspector(mtm, panel),
    }
}

fn inspector(mtm: MainThreadMarker, panel: &DebugPanel) -> InspectorUi {
    let page = NSView::new(mtm);
    let (list, outline) = outline(
        mtm,
        panel,
        t("Variablen und überwachte Ausdrücke"),
        Some(sel!(ideDebugEditValue:)),
    );
    let watch = NSTextField::new(mtm);
    watch.setPlaceholderString(Some(&ns(t("Ausdruck überwachen …"))));
    watch.setAccessibilityLabel(Some(&ns(t("Neuer überwachter Ausdruck"))));
    ui_size::set_font(&watch, &small_system());
    set_action(&watch, panel, sel!(ideDebugAddWatch:));
    // SAFETY: The field holds its delegate weakly; the panel registry keeps the panel alive.
    unsafe { watch.setDelegate(Some(ProtocolObject::from_ref(panel))) };
    // The list draws no grey of its own, so the inspector reads as one surface below the window's tab bar.
    outline.setBackgroundColor(&NSColor::clearColor());
    list.setDrawsBackground(false);
    let title = ide_ui_common::panel::heading(mtm, t("Inspektor"));
    // Nil target: the window controller in the responder chain answers it, as the menu item does.
    let close = ide_ui_common::panel::header_button(mtm, "xmark", t("Schließen"), None, sel!(ideToggleInspector:));
    page.addSubview(&title);
    page.addSubview(&close);
    page.addSubview(&list);
    let watch_frame = ide_ui_common::util::framed_field(&watch, 5.0);
    page.addSubview(&watch_frame);
    auto_layout(&[&title, &close, &list, &watch_frame]);
    let guide = page.safeAreaLayoutGuide();
    activate([
        scaling(title.topAnchor().constraintEqualToAnchor(&guide.topAnchor()), MARGIN),
        title
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&page.leadingAnchor(), MARGIN + 4.0),
        scaling(
            title
                .trailingAnchor()
                .constraintLessThanOrEqualToAnchor(&close.leadingAnchor()),
            -4.0,
        ),
        close.centerYAnchor().constraintEqualToAnchor(&title.centerYAnchor()),
        close
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&page.trailingAnchor(), -ide_ui_common::panel::ACCESSORY_INSET),
        scaling(list.topAnchor().constraintEqualToAnchor(&title.bottomAnchor()), 4.0),
        list.leadingAnchor().constraintEqualToAnchor(&page.leadingAnchor()),
        list.trailingAnchor().constraintEqualToAnchor(&page.trailingAnchor()),
        scaling(
            list.bottomAnchor().constraintEqualToAnchor(&watch_frame.topAnchor()),
            -6.0,
        ),
        watch_frame
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&page.leadingAnchor(), MARGIN),
        watch_frame
            .trailingAnchor()
            .constraintEqualToAnchor_constant(&page.trailingAnchor(), -MARGIN),
        scaling(
            watch_frame.bottomAnchor().constraintEqualToAnchor(&page.bottomAnchor()),
            -MARGIN,
        ),
    ]);
    InspectorUi {
        page,
        outline,
        #[cfg(feature = "selftest")]
        watch,
    }
}

/// The six controls of the title row (E94), SF Symbols named for VoiceOver.
fn header(mtm: MainThreadMarker, panel: &DebugPanel) -> (Retained<NSStackView>, Vec<Retained<NSButton>>) {
    let stack = ide_ui_common::panel::header_row(mtm);
    let keymap = ide_ui_common::workbench::keymap();
    let controls: Vec<Retained<NSButton>> = Command::CONTROLS
        .into_iter()
        .enumerate()
        .map(|(index, command)| {
            let (symbol, name) = control_look(command);
            let button = ide_ui_common::panel::header_button(mtm, symbol, name, Some(panel), sel!(ideDebugControl:));
            button.setTag(isize::try_from(index).unwrap_or(-1));
            if let Some(keys) = shortcut_of(command).and_then(|c| keymap.key(c)) {
                button.setToolTip(Some(&ns(&format!("{name} ({})", key_symbols(keys)))));
            }
            button.setEnabled(false);
            stack.addArrangedSubview(&button);
            button
        })
        .collect();
    (stack, controls)
}

/// The configurations to start with and the button that starts the chosen one.
fn start_row(
    mtm: MainThreadMarker,
    panel: &DebugPanel,
) -> (Retained<NSStackView>, Retained<NSPopUpButton>, Retained<NSButton>) {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    ui_size::follow_spacing(&row, space::S);
    let choices = NSPopUpButton::initWithFrame_pullsDown(
        NSPopUpButton::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(160.0, 24.0)),
        false,
    );
    ui_size::follow_control_size(&choices, NSControlSize::Small);
    ui_size::set_font(&choices, &small_system());
    choices.setAccessibilityLabel(Some(&ns(t("Startkonfiguration"))));
    choices.setToolTip(Some(&ns(t("Startkonfiguration"))));
    set_action(&choices, panel, sel!(ideDebugChoose:));
    choices.setContentCompressionResistancePriority_forOrientation(200.0, NSLayoutConstraintOrientation::Horizontal);
    let image = ide_ui_common::util::symbol("play.fill", t("Starten")).unwrap_or_default();
    // SAFETY: A nil target sends the action along the responder chain; `set_action` aims it at the panel.
    let start = unsafe { NSButton::buttonWithImage_target_action(&image, None, Some(sel!(ideDebugStart:)), mtm) };
    set_action(&start, panel, sel!(ideDebugStart:));
    ui_size::follow_control_size(&start, NSControlSize::Small);
    // Without a symbol configuration the button sizes its symbol by its font.
    ui_size::set_system_font(&start, BODY);
    start.setToolTip(Some(&ns(t("Starten"))));
    ide_ui_common::util::set_label(&start, Some(t("Starten")));
    row.addArrangedSubview(&choices);
    row.addArrangedSubview(&start);
    (row, choices, start)
}

/// The note of a folder the user does not trust: nothing it configures starts, the debugger neither (E22); in a
/// remote workspace, the note that nothing runs on the server before the user let it (E209).
fn untrusted(mtm: MainThreadMarker, panel: &DebugPanel) -> Retained<NSStackView> {
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setAlignment(NSLayoutAttribute::Leading);
    ui_size::follow_spacing(&stack, space::XS);
    // A remote workspace's copy is never trusted; its programs run on the server after the yes for it (E209).
    let (words, button) = if Place::of(panel).is_remote() {
        (
            t("Debuggen startet Programme auf dem Server und geht erst, wenn du dort Ausführen erlaubst."),
            t("Auf dem Server ausführen …"),
        )
    } else {
        (
            t("Debuggen startet Programme des Ordners und geht erst, wenn du ihm vertraust."),
            t("Ordner vertrauen …"),
        )
    };
    let note = NSTextField::wrappingLabelWithString(&ns(words), mtm);
    note.setTextColor(Some(&paint::text_muted()));
    ui_size::set_font(&note, &small_system());
    let trust = ide_ui_common::util::borderless_button(mtm, button, Some(panel), sel!(ideDebugTrust:));
    ui_size::set_system_font(&trust, BODY);
    trust.setContentTintColor(Some(&paint::accent()));
    stack.addArrangedSubview(&note);
    stack.addArrangedSubview(&trust);
    stack
}

/// A list of `panel`'s, in a scroll view, named `name` for VoiceOver; `double` runs on a double click.
fn outline(
    mtm: MainThreadMarker,
    panel: &DebugPanel,
    name: &str,
    double: Option<Sel>,
) -> (Retained<NSScrollView>, Retained<NSOutlineView>) {
    let view = DebugOutlineView::new(mtm, ide_ui_common::panel::LIST_FRAME);
    let scroll = ide_ui_common::panel::source_list_outline(mtm, &view, "debug", name);
    // In place of the source list's own row height: the delegate gives each row its height.
    ui_size::follow_row_heights(&view);
    ide_ui_common::util::set_outline_source(&view, panel);
    if let Some(double) = double {
        ide_ui_common::util::set_double_action(&view, panel, double);
    }
    ide_ui_common::util::context_menu(mtm, &view, panel);
    (scroll, view.into_super())
}

/// `constraint` with the length `base` at the interface size, now and after a change.
fn scaling(constraint: Retained<NSLayoutConstraint>, base: f64) -> Retained<NSLayoutConstraint> {
    ui_size::follow_length(&constraint, base);
    constraint
}
