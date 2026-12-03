//! A workspace's row of the sidebar as a table cell view, sized by the interface size of the settings as the panels size their
//! sidebar, and tinted as the system tints a source list: icons in the accent colour, white on the emphasized selection.

use std::cell::{OnceCell, RefCell};
use std::path::Path;

use ide_ui_common::{
    ui_size,
    util::{guarded, label, ns},
};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::sel;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSBackgroundStyle, NSButton, NSCellImagePosition, NSColor, NSFont, NSFontTextStyle,
    NSFontTextStyleBody, NSFontTextStyleSubheadline, NSImageView, NSLayoutAttribute, NSLayoutConstraint,
    NSLayoutConstraintOrientation, NSLineBreakMode, NSStackView, NSStackViewGravity, NSTableCellView, NSTextAlignment,
    NSTextField, NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSArray, NSDictionary, NSObjectProtocol, NSRect, NSString};
use splat_i18n::{t, tf};

use crate::model::{Connection, Mark, Panel, Workspace};

/// The point size of the status dot.
const DOT: f64 = 6.0;
/// Where the dot's centre sits from the cell's trailing and top edge: in the middle of the selection's rounded corner.
const CORNER: (f64, f64) = (1.0, 6.0);
/// The pencil's size against the panel switches'.
const PENCIL_SCALE: f64 = 0.8;
/// The room between a row's two lines.
const LINE_GAP: f64 = 1.0;
/// How much wider and taller than its symbol a panel switch is, so that it is easy to hit.
const SWITCH_PADDING: f64 = 9.0;
/// The width of a digit against its font's point size.
const DIGIT_WIDTH: f64 = 0.62;

/// How a row looks at the interface size.
pub(crate) struct Size {
    heading: Retained<NSFont>,
    detail: Retained<NSFont>,
    /// The room above and below the two lines.
    padding: f64,
    /// The point size of the panel switches' symbols.
    switch: f64,
    /// The digits of the largest number of changed files among the rows, which every row keeps room for so that the
    /// switches of all rows line up.
    count_digits: usize,
    /// The interface size it was made for, by its bits.
    interface: u64,
}

/// The fonts of a row's two lines and the interface size they were made for, by its bits.
struct Fonts {
    interface: u64,
    heading: Retained<NSFont>,
    detail: Retained<NSFont>,
}

thread_local! {
    static FONTS: RefCell<Option<Fonts>> = const { RefCell::new(None) };
}

impl Size {
    /// The size at the interface size, with room for a number of changed files of `count_digits` digits; at the
    /// default it is the medium of macOS's three sidebar sizes.
    pub(crate) fn of(count_digits: usize) -> Size {
        let interface = ui_size::current().to_bits();
        let (heading, detail) = FONTS.with(|fonts| {
            let mut fonts = fonts.borrow_mut();
            if let Some(kept) = fonts.as_ref().filter(|kept| kept.interface == interface) {
                return (kept.heading.clone(), kept.detail.clone());
            }
            // SAFETY: AppKit sets its exported text style constants when it loads and never changes them.
            let (heading, detail) = unsafe { (NSFontTextStyleBody, NSFontTextStyleSubheadline) };
            let made = Fonts {
                interface,
                heading: ui_size::font_like(&text_style(heading)),
                detail: ui_size::font_like(&text_style(detail)),
            };
            let pair = (made.heading.clone(), made.detail.clone());
            *fonts = Some(made);
            pair
        });
        Size {
            heading,
            detail,
            padding: ui_size::scaled(6.0),
            switch: ui_size::scaled(13.0),
            count_digits,
            interface,
        }
    }

    /// The width of the Git switch with the number of changed files beside its symbol.
    #[expect(clippy::cast_precision_loss, reason = "a few digits")]
    fn counting_switch(&self) -> f64 {
        let digits = (self.count_digits as f64 * self.detail.pointSize() * DIGIT_WIDTH).ceil();
        self.switch + ui_size::scaled(SWITCH_PADDING) - 1.0 + digits
    }

    /// The height of a row, the same for every row whether it has a second line or not.
    pub(crate) fn row_height(&self) -> f64 {
        (line_height(&self.heading) + ui_size::scaled(LINE_GAP) + line_height(&self.detail) + 2.0 * self.padding).ceil()
    }

    /// The identifier the table keeps the rows made at this size under for reuse, with panel switches or without.
    pub(crate) fn identifier(&self, toggles: bool) -> Retained<NSString> {
        ns(&format!("workspace.{}.{:x}", u8::from(toggles), self.interface))
    }
}

fn text_style(style: &NSFontTextStyle) -> Retained<NSFont> {
    // SAFETY: An empty options dictionary is a valid argument.
    unsafe { NSFont::preferredFontForTextStyle_options(style, &NSDictionary::new()) }
}

fn line_height(font: &NSFont) -> f64 {
    (font.ascender() - font.descender() + font.leading()).ceil()
}

/// The views of a row, made once and filled anew for whichever workspace the row shows.
struct Parts {
    heading: Retained<NSTextField>,
    detail: Retained<NSTextField>,
    second: Retained<NSStackView>,
    dot: Retained<NSImageView>,
    pencil: Option<Retained<NSButton>>,
    switches: Option<Switches>,
}

/// The switches at the end of a row's second line: the Git panel's and the file list's, and the connection's for a
/// remote workspace.
struct Switches {
    row: Retained<NSStackView>,
    git: Retained<NSButton>,
    /// The Git switch's width without a number beside its symbol, and with one.
    git_plain: Retained<NSLayoutConstraint>,
    git_counting: Retained<NSLayoutConstraint>,
    files: Retained<NSButton>,
    connection: Retained<NSButton>,
}

/// What a cell keeps: its views, the buttons that show with the colour each shows while its row is not emphasized, and
/// the interface size it was made at.
pub(crate) struct Ivars {
    parts: OnceCell<Parts>,
    toggles: RefCell<Vec<(Retained<NSButton>, Retained<NSColor>)>>,
    interface: std::cell::Cell<u64>,
}

define_class!(
    // SAFETY: NSTableCellView has no subclassing requirements and `Cell` does not implement Drop.
    #[unsafe(super(NSTableCellView, NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermSidebarCell"]
    #[ivars = Ivars]
    pub(crate) struct Cell;

    unsafe impl NSObjectProtocol for Cell {}

    impl Cell {
        #[unsafe(method(setBackgroundStyle:))]
        fn set_background_style(&self, style: NSBackgroundStyle) {
            guarded((), || {
                // SAFETY: NSTableCellView's own setter, with the style AppKit passed.
                let _: () = unsafe { msg_send![super(self), setBackgroundStyle: style] };
                self.tint(style);
            });
        }
    }
);

impl Cell {
    /// A row at `size`, empty until [`Cell::show`] fills it. With `toggles`, its second line ends in the switches of
    /// its panels, which send their actions there, and its name in the pencil that renames it.
    pub(crate) fn new(mtm: MainThreadMarker, size: &Size, toggles: Option<&AnyObject>) -> Retained<Cell> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            parts: OnceCell::new(),
            toggles: RefCell::new(Vec::new()),
            interface: std::cell::Cell::new(size.interface),
        });
        // SAFETY: NSView's designated initializer, called once on the newly allocated object.
        let this: Retained<Cell> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
        let parts = this.build(size, toggles);
        let _ = this.ivars().parts.set(parts);
        this.setIdentifier(Some(&size.identifier(toggles.is_some())));
        this
    }

    /// Whether it was made at `size`'s interface size, so that it can show a row at `size`.
    pub(crate) fn fits(&self, size: &Size) -> bool {
        self.ivars().interface.get() == size.interface
    }

    fn build(&self, size: &Size, toggles: Option<&AnyObject>) -> Parts {
        let mtm = self.mtm();
        let heading = text(mtm, "", &size.heading);
        heading.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
        let detail = text(mtm, "", &size.detail);
        detail.setTextColor(Some(&NSColor::secondaryLabelColor()));
        let first = line(mtm, &heading);
        let pencil = toggles.map(|target| {
            let pencil = pencil(mtm, size, target);
            first.addView_inGravity(&pencil, NSStackViewGravity::Leading);
            heading.setContentHuggingPriority_forOrientation(750.0, NSLayoutConstraintOrientation::Horizontal);
            pencil
        });
        let second = line(mtm, &detail);
        let lines = NSStackView::stackViewWithViews(&NSArray::from_slice(&[&*first as &NSView, &*second]), mtm);
        lines.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
        lines.setAlignment(NSLayoutAttribute::Width);
        lines.setSpacing(ui_size::scaled(LINE_GAP));
        lines.setTranslatesAutoresizingMaskIntoConstraints(false);
        self.addSubview(&lines);
        let switches = toggles.map(|target| switches(mtm, size, target));
        match &switches {
            Some(switches) => {
                self.addSubview(&switches.row);
                ide_ui_common::util::activate([
                    switches
                        .row
                        .trailingAnchor()
                        .constraintEqualToAnchor_constant(&self.trailingAnchor(), -ide_ui_common::style::space::XXS),
                    switches
                        .row
                        .centerYAnchor()
                        .constraintEqualToAnchor(&self.centerYAnchor()),
                    lines.trailingAnchor().constraintEqualToAnchor_constant(
                        &switches.row.leadingAnchor(),
                        -ide_ui_common::style::space::S,
                    ),
                ]);
            }
            None => ide_ui_common::util::activate([lines
                .trailingAnchor()
                .constraintEqualToAnchor_constant(&self.trailingAnchor(), -ide_ui_common::style::space::XS)]),
        }
        ide_ui_common::util::activate([
            lines.leadingAnchor().constraintEqualToAnchor(&self.leadingAnchor()),
            lines.centerYAnchor().constraintEqualToAnchor(&self.centerYAnchor()),
        ]);
        // The dot sits in the row's top trailing corner, at the same height in every row, and takes no room.
        let dot = dot(mtm);
        dot.setTranslatesAutoresizingMaskIntoConstraints(false);
        dot.setHidden(true);
        self.addSubview(&dot);
        ide_ui_common::util::activate([
            dot.centerXAnchor()
                .constraintEqualToAnchor_constant(&self.trailingAnchor(), -CORNER.0),
            dot.centerYAnchor()
                .constraintEqualToAnchor_constant(&self.topAnchor(), CORNER.1),
        ]);
        self.setAccessibilityElement(true);
        // SAFETY: AppKit sets its exported constants when it loads and never changes them.
        self.setAccessibilityRole(Some(unsafe { objc2_app_kit::NSAccessibilityGroupRole }));
        // Not the cell's text field: AppKit dims that one on a source list's emphasized selection to a pale blue.
        Parts {
            heading,
            detail,
            second,
            dot,
            pencil,
            switches,
        }
    }

    /// Shows `workspace` at `size`, its name with the pencil where `pencil` and the workspace can be renamed.
    pub(crate) fn show(&self, workspace: &Workspace, home: &Path, size: &Size, pencil: bool) {
        let Some(parts) = self.ivars().parts.get() else { return };
        set_text(&parts.heading, &workspace.name);
        let detail = workspace.detail(home);
        set_text(&parts.detail, &detail);
        // A row without a second line shows its name alone at the row's middle.
        set_hidden(&parts.second, detail.is_empty());
        let mut toggles = Vec::new();
        if let Some(button) = &parts.pencil {
            let shown = pencil && !workspace.fixed;
            set_hidden(button, !shown);
            button.setTag(tag(workspace.id));
            if shown {
                toggles.push((button.clone(), NSColor::tertiaryLabelColor()));
            }
        }
        if let Some(switches) = &parts.switches {
            show_switches(switches, workspace, size, &mut toggles);
        }
        match workspace.mark() {
            Some(mark) => {
                parts.dot.setContentTintColor(Some(&mark_color(mark)));
                set_hidden(&parts.dot, false);
            }
            None => set_hidden(&parts.dot, true),
        }
        *self.ivars().toggles.borrow_mut() = toggles;
        self.tint(self.backgroundStyle());
        self.setAccessibilityLabel(Some(&ns(&workspace.spoken(home))));
    }

    /// The field that shows the workspace's name.
    pub(crate) fn name(&self) -> Option<Retained<NSTextField>> {
        self.ivars().parts.get().map(|parts| parts.heading.clone())
    }

    /// Whether the row shows the pencil that renames its workspace.
    pub(crate) fn has_pencil(&self) -> bool {
        self.ivars()
            .parts
            .get()
            .and_then(|parts| parts.pencil.as_ref())
            .is_some_and(|pencil| !pencil.isHidden())
    }

    /// The buttons take the colour of the selection's text on the emphasized selection, else their own.
    fn tint(&self, style: NSBackgroundStyle) {
        let emphasized = style == NSBackgroundStyle::Emphasized;
        let white = NSColor::alternateSelectedControlTextColor();
        for (button, tint) in self.ivars().toggles.borrow().iter() {
            button.setContentTintColor(Some(if emphasized { &white } else { tint }));
        }
    }
}

/// The pencil after the name, which turns the name into a field to rename the workspace.
fn pencil(mtm: MainThreadMarker, size: &Size, target: &AnyObject) -> Retained<NSButton> {
    let title = t("Arbeitsbereich umbenennen");
    let pencil = ide_ui_common::util::symbol_button(
        mtm,
        "pencil",
        title,
        size.switch * PENCIL_SCALE,
        Some(target),
        sel!(termSidebarEditName:),
    );
    pencil.setToolTip(Some(&ns(title)));
    pencil.setHidden(true);
    pencil
}

/// The switches of a row: the connection's, the Git panel's and the file list's, all hidden until a row shows.
fn switches(mtm: MainThreadMarker, size: &Size, target: &AnyObject) -> Switches {
    let row = NSStackView::new(mtm);
    row.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    row.setTranslatesAutoresizingMaskIntoConstraints(false);
    let side = size.switch + ui_size::scaled(SWITCH_PADDING);
    let button = |symbol: &str, label: &str, action| {
        let button = ide_ui_common::util::symbol_button(mtm, symbol, label, size.switch, Some(target), action);
        button.setTranslatesAutoresizingMaskIntoConstraints(false);
        button.setHidden(true);
        row.addArrangedSubview(&button);
        button
    };
    let connection = button("network", "", sel!(termSidebarRemote:));
    let git = button("arrow.triangle.branch", t("Git"), sel!(termSidebarToggleGit:));
    let files = button("folder", t("Dateien"), sel!(termSidebarToggleFiles:));
    let git_plain = git.widthAnchor().constraintEqualToConstant(side);
    let git_counting = git
        .widthAnchor()
        .constraintGreaterThanOrEqualToConstant(size.counting_switch());
    ide_ui_common::util::activate([
        connection.widthAnchor().constraintEqualToConstant(side),
        connection.heightAnchor().constraintEqualToConstant(side),
        git.heightAnchor().constraintEqualToConstant(side),
        files.widthAnchor().constraintEqualToConstant(side),
        files.heightAnchor().constraintEqualToConstant(side),
        git_plain.clone(),
    ]);
    Switches {
        row,
        git,
        git_plain,
        git_counting,
        files,
        connection,
    }
}

/// Shows the switches of `workspace`'s row, adding each that shows to `toggles` with its colour: the connection's, the
/// Git switch and the file list's for a remote workspace, else the Git switch, only for a folder in a repository, and
/// the file list's; the Git switch with the number of changed files before its symbol, each in the accent colour while
/// its panel is open.
fn show_switches(
    switches: &Switches,
    workspace: &Workspace,
    size: &Size,
    toggles: &mut Vec<(Retained<NSButton>, Retained<NSColor>)>,
) {
    let tag = tag(workspace.id);
    switches.row.setSpacing(if size.count_digits > 0 {
        ide_ui_common::style::space::XXS
    } else {
        ide_ui_common::style::space::NONE
    });
    if let Some(remote) = &workspace.remote {
        // The file list reads the workspace's copy (E217); Git runs on the server, whose repository no look at this
        // Mac finds, so its switch always shows and the panel says what is there (E212).
        set_hidden(&switches.git, false);
        set_hidden(&switches.files, false);
        set_hidden(&switches.connection, false);
        show_count(switches, workspace.changes, size);
        show_panel_switch(&switches.git, Panel::Git, workspace, tag, toggles);
        show_panel_switch(&switches.files, Panel::Files, workspace, tag, toggles);
        let button = &switches.connection;
        let label = tf("Verbindung zu {}", &[&remote.account]);
        button.setTag(tag);
        let tint = match remote.connection {
            Connection::Connected => NSColor::secondaryLabelColor(),
            Connection::Connecting => NSColor::tertiaryLabelColor(),
            Connection::Disconnected => NSColor::systemOrangeColor(),
            Connection::Failed => NSColor::systemRedColor(),
        };
        button.setToolTip(Some(&ns(&tf("{}: {}", &[&label, remote.connection.spoken()]))));
        button.setAccessibilityLabel(Some(&ns(&tf("{}, {}", &[&label, remote.connection.spoken()]))));
        toggles.push((button.clone(), tint));
        return;
    }
    set_hidden(&switches.connection, true);
    set_hidden(&switches.git, workspace.branch.is_none());
    set_hidden(&switches.files, false);
    show_count(switches, workspace.changes, size);
    for (panel, button) in [(Panel::Git, &switches.git), (Panel::Files, &switches.files)] {
        if !button.isHidden() {
            show_panel_switch(button, panel, workspace, tag, toggles);
        }
    }
}

/// Shows the switch `button` of `panel` in `workspace`'s row, in the accent colour while the panel is open, and adds
/// it to `toggles`.
fn show_panel_switch(
    button: &Retained<NSButton>,
    panel: Panel,
    workspace: &Workspace,
    tag: isize,
    toggles: &mut Vec<(Retained<NSButton>, Retained<NSColor>)>,
) {
    let open = workspace.panels.contains(&panel);
    let label = match panel {
        Panel::Files => t("Dateien"),
        Panel::Git => t("Git"),
    };
    button.setTag(tag);
    let tint = if open {
        NSColor::controlAccentColor()
    } else {
        NSColor::secondaryLabelColor()
    };
    let spoken = match (panel, workspace.changes) {
        (Panel::Git, changes @ 1..) => tf("{}, geänderte Dateien: {}", &[label, &changes.to_string()]),
        _ => label.to_string(),
    };
    let state = if open { t("geöffnet") } else { t("geschlossen") };
    button.setAccessibilityLabel(Some(&ns(&tf("{}, {}", &[&spoken, state]))));
    toggles.push((button.clone(), tint));
}

/// Shows `changes`, the number of changed files, before the Git switch's symbol while the rows keep room for one.
fn show_count(switches: &Switches, changes: usize, size: &Size) {
    let counts = size.count_digits > 0;
    let git = &switches.git;
    if counts {
        switches.git_plain.setActive(false);
        switches.git_counting.setConstant(size.counting_switch());
        switches.git_counting.setActive(true);
        let title = if changes > 0 {
            changes.to_string()
        } else {
            String::new()
        };
        set_title(git, &title);
        git.setImagePosition(NSCellImagePosition::ImageTrailing);
        git.setAlignment(NSTextAlignment::Right);
        git.setFont(Some(&size.detail));
    } else {
        switches.git_counting.setActive(false);
        switches.git_plain.setActive(true);
        set_title(git, "");
        git.setImagePosition(NSCellImagePosition::ImageOnly);
    }
}

fn tag(id: u64) -> isize {
    isize::try_from(id).unwrap_or(isize::MAX)
}

/// Sets `field`'s text where it differs, which would lay the row out again for nothing.
fn set_text(field: &NSTextField, text: &str) {
    let text = ns(text);
    if field.stringValue() != text {
        field.setStringValue(&text);
    }
}

fn set_title(button: &NSButton, title: &str) {
    let title = ns(title);
    if button.title() != title {
        button.setTitle(&title);
    }
}

fn set_hidden(view: &NSView, hidden: bool) {
    if view.isHidden() != hidden {
        view.setHidden(hidden);
    }
}

fn text(mtm: MainThreadMarker, value: &str, font: &NSFont) -> Retained<NSTextField> {
    let field = label(mtm, value);
    field.setFont(Some(font));
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    field.setAllowsExpansionToolTips(true);
    field.setAccessibilityElement(false);
    field
}

/// A line of the row: `text` at its leading edge, taking the room the views at its trailing edge leave.
fn line(mtm: MainThreadMarker, text: &NSTextField) -> Retained<NSStackView> {
    let line = NSStackView::new(mtm);
    line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
    line.setSpacing(ide_ui_common::style::space::S);
    // The stack must not hug its views, so that its trailing views keep to the row's trailing edge.
    line.setHuggingPriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
    text.setContentCompressionResistancePriority_forOrientation(250.0, NSLayoutConstraintOrientation::Horizontal);
    line.addView_inGravity(text, NSStackViewGravity::Leading);
    line
}

/// The colour of `mark`'s dot, as a tab's: green while an agent works, red while one waits for the user.
pub fn mark_color(mark: Mark) -> Retained<NSColor> {
    match mark {
        Mark::Works => NSColor::systemGreenColor(),
        Mark::Waits => NSColor::systemRedColor(),
    }
}

/// The dot, tinted for a mark as the row shows one.
fn dot(mtm: MainThreadMarker) -> Retained<NSImageView> {
    let dot = NSImageView::new(mtm);
    dot.setImage(ide_ui_common::util::symbol_at("circle.fill", "", ui_size::scaled(DOT)).as_deref());
    ide_ui_common::util::hide_from_voiceover(&dot);
    dot
}
