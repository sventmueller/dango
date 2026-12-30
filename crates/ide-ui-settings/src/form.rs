//! The parts every settings page is built from, so all pages share one margin, one width, one type scale and the look
//! of macOS's own settings: sections of a heading, a note and a group, a rounded box whose rows show their title at the
//! leading edge and their control at the trailing one, with a line between each two; lists in the same box.

mod list;
mod redraw;
pub mod sheet;
mod status;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{
    NSBox, NSButton, NSColor, NSControlSize, NSFont, NSLayoutAttribute, NSLayoutConstraintOrientation, NSPopUpButton,
    NSStackView, NSSwitch, NSTextField, NSTokenField, NSUserInterfaceItemIdentification, NSView,
};
use objc2_foundation::{NSArray, NSLocale, NSString};

use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::{activate, label, ns, set_action};

pub use list::{cell, plain_cell, table, text_rows};
pub use redraw::redraw;
pub use status::{Mood, problem_saying, sign};

/// The room between a page's content and the edges of the area it shows in.
pub const MARGIN: f64 = 20.0;
/// The room above a page's content.
pub const TOP: f64 = 8.0;
/// The width of every group and every page's content, so the pages line up from one to the next.
pub const WIDTH: f64 = 520.0;
/// The room between a group's edges and what its rows show.
pub const PADDING: f64 = 12.0;
/// The room above and below what a row of a group shows.
pub const INSET: f64 = 9.0;
/// The corners of a group.
pub const RADIUS: f64 = 8.0;
const COLUMN_GAP: f64 = 16.0;
/// The width left for a control or a value that stands next to a row's title.
pub const CONTROLS: f64 = WIDTH - 2.0 * PADDING - 150.0 - COLUMN_GAP;
/// The width of a text that stands under a row's title and control.
pub const TEXT: f64 = WIDTH - 2.0 * PADDING;
const LINE_GAP: f64 = 6.0;
/// The height of a row's line at the least, that of a pop-up button or a stepper, so rows of one line are as tall
/// whatever control they hold.
const LINE_HEIGHT: f64 = 25.0;
const GAP: f64 = 10.0;
const AFTER_HEADING: f64 = 6.0;
const BEFORE_HEADING: f64 = 24.0;
const HEADING: &str = "settings.heading";
const SECTIONS: &str = "settings.sections";
const ROW: &str = "settings.row";
const LINE: &str = "settings.line";
const EXTRA: &str = "settings.extra";
const GROUP: &str = "settings.group";

pub fn heading(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    heading_of(&label(mtm, plain(text)))
}

/// `heading`, a label whose text changes, as a section's heading.
pub fn heading_of(heading: &NSTextField) -> Retained<NSView> {
    heading.setFont(Some(&NSFont::boldSystemFontOfSize(NSFont::systemFontSize())));
    heading.setIdentifier(Some(&ns(HEADING)));
    heading.retain().into_super().into_super()
}

/// `text` without the colon a title ended in: macOS's settings title their rows and sections without one, and the
/// translations keep the colon the same keys have elsewhere.
pub fn plain(text: &str) -> &str {
    let text = text.trim_end();
    text.strip_suffix(':')
        .or_else(|| text.strip_suffix('：'))
        .unwrap_or(text)
        .trim_end()
}

/// The small grey text that explains a section or a control, wrapped at `width`.
pub fn note_field(mtm: MainThreadMarker, text: &str, width: f64) -> Retained<NSTextField> {
    let note = build::wrapping(mtm, text);
    note.setFont(Some(&ide_ui_common::style::small_system()));
    note.setTextColor(Some(&paint::text_muted()));
    note.setPreferredMaxLayoutWidth(width);
    note
}

/// The note under a section's heading, as wide as the page.
pub fn note(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    note_field(mtm, text, WIDTH).into_super().into_super()
}

/// A value a group shows rather than lets the user change, wrapped at the controls' width.
pub fn value(mtm: MainThreadMarker, text: &str) -> Retained<NSTextField> {
    let value = build::wrapping(mtm, text);
    value.setPreferredMaxLayoutWidth(CONTROLS);
    value
}

/// The red line that says what went wrong in a section, hidden until there is something to say.
pub fn problem(mtm: MainThreadMarker) -> Retained<NSTextField> {
    let problem = build::wrapping(mtm, "");
    problem.setTextColor(Some(&paint::red()));
    problem.setPreferredMaxLayoutWidth(WIDTH);
    problem.setHidden(true);
    problem
}

pub fn switch(mtm: MainThreadMarker, target: &AnyObject, action: Sel, on: bool) -> Retained<NSSwitch> {
    let switch = NSSwitch::new(mtm);
    switch.setControlSize(NSControlSize::Small);
    set_on(&switch, on);
    set_action(&switch, target, action);
    switch
}

pub fn set_on(switch: &NSSwitch, on: bool) {
    switch.setState(isize::from(on));
}

/// A menu of `titles` with the one at `chosen` picked.
pub fn popup<T: AsRef<str>>(
    mtm: MainThreadMarker,
    (target, action): (&AnyObject, Sel),
    titles: impl IntoIterator<Item = T>,
    chosen: usize,
) -> Retained<NSPopUpButton> {
    let popup = NSPopUpButton::new(mtm);
    for title in titles {
        popup.addItemWithTitle(&ns(title.as_ref()));
    }
    choose(&popup, chosen);
    set_action(&popup, target, action);
    popup
}

/// A field `width` wide for several entries, which a comma ends.
pub fn entries_field(mtm: MainThreadMarker, width: f64) -> Retained<NSTokenField> {
    let field = NSTokenField::new(mtm);
    field.setPreferredMaxLayoutWidth(width);
    if let Some(cell) = field.cell() {
        cell.setWraps(true);
        cell.setSendsActionOnEndEditing(true);
    }
    build::fixed_width(&field, width);
    field
}

pub fn entries(field: &NSTokenField) -> Vec<String> {
    let Some(value) = field.objectValue() else {
        return Vec::new();
    };
    match value.downcast::<NSArray>() {
        Ok(array) => array
            .iter()
            .filter_map(|entry| entry.downcast::<NSString>().ok())
            .map(|entry| entry.to_string())
            .collect(),
        Err(value) => value
            .downcast::<NSString>()
            .map(|text| vec![text.to_string()])
            .unwrap_or_default(),
    }
}

pub fn set_entries(field: &NSTokenField, entries: &[String]) {
    let entries: Vec<Retained<NSString>> = entries.iter().map(|entry| ns(entry)).collect();
    // SAFETY: A token field takes an array of strings as its value, one per token.
    unsafe { field.setObjectValue(Some(&NSArray::<NSString>::from_retained_slice(&entries))) };
}

pub fn choose(popup: &NSPopUpButton, index: usize) {
    popup.selectItemAtIndex(isize::try_from(index).unwrap_or(-1));
}

/// The place of the item `sender`, a menu, has picked.
pub fn chosen(sender: Option<&AnyObject>) -> Option<usize> {
    let popup = sender?.downcast_ref::<NSPopUpButton>()?;
    usize::try_from(popup.indexOfSelectedItem()).ok()
}

/// Whether `sender`, a switch or a checkbox, is on.
pub fn is_on(sender: Option<&AnyObject>) -> bool {
    let Some(sender) = sender else { return false };
    if let Some(switch) = sender.downcast_ref::<NSSwitch>() {
        return switch.state() != 0;
    }
    sender
        .downcast_ref::<NSButton>()
        .is_some_and(|button| button.state() != 0)
}

/// A row of a group: its title, what stands at its trailing edge, and the view in it the title lines up with. A row
/// made by [`Row::under`] goes under the row before it.
pub struct Row {
    title: Option<Retained<NSTextField>>,
    detail: Option<Retained<NSTextField>>,
    content: Retained<NSView>,
    baseline: Retained<NSView>,
    /// What stands before the title, such as the symbol of a state.
    before: Option<Retained<NSView>>,
    under: bool,
}

impl Row {
    /// `control` titled `title`, which VoiceOver also reads as the control's name when it is a control.
    pub fn new(mtm: MainThreadMarker, title: &str, control: &NSView) -> Row {
        let caption = build::wrapping(mtm, plain(title));
        if let Some(control) = control.downcast_ref::<objc2_app_kit::NSControl>()
            && control
                .downcast_ref::<NSTextField>()
                .is_none_or(NSTextField::isEditable)
        {
            ide_ui_common::util::set_title_element(control, &caption);
        }
        Row {
            title: Some(caption),
            detail: None,
            content: control.retain(),
            baseline: control.retain(),
            before: None,
            under: false,
        }
    }

    /// `content`, several views side by side, titled `title` and lined up with `baseline`, one of them.
    pub fn group(mtm: MainThreadMarker, title: &str, content: &NSView, baseline: &NSView) -> Row {
        Row {
            content: content.retain(),
            ..Row::new(mtm, title, baseline)
        }
    }

    /// `content` titled by `title`, a label whose text changes.
    #[cfg(feature = "dictation")]
    pub fn labelled(title: &NSTextField, content: &NSView) -> Row {
        Row {
            title: Some(title.retain()),
            detail: None,
            content: content.retain(),
            baseline: content.retain(),
            before: None,
            under: false,
        }
    }

    /// The row with `text` in small grey type under its title.
    pub fn detail(self, mtm: MainThreadMarker, text: &str) -> Row {
        let detail = note_field(mtm, text, CONTROLS);
        Row {
            detail: Some(detail),
            ..self
        }
    }

    /// The row with `view`, such as the symbol of a state, before its title.
    pub fn before(self, view: &NSView) -> Row {
        Row {
            before: Some(view.retain()),
            ..self
        }
    }

    /// The text under the title.
    pub fn detail_field(&self) -> Option<&NSTextField> {
        self.detail.as_deref()
    }

    pub fn caption(&self) -> Option<&NSTextField> {
        self.title.as_deref()
    }

    /// `view` under the row before it: a text at the leading edge, anything else at the trailing one.
    pub fn under(view: &NSView) -> Row {
        Row {
            title: None,
            detail: None,
            content: view.retain(),
            baseline: view.retain(),
            before: None,
            under: true,
        }
    }
}

/// Views side by side, for a row of a group.
pub fn line(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    build::row(mtm, ide_ui_common::style::space::S, views).into_super()
}

pub fn grid(mtm: MainThreadMarker, rows: &[Row]) -> Retained<NSView> {
    let group = rows_stack(mtm);
    fill(&group, rows);
    boxed(mtm, &group).into_super()
}

/// A page's sections as its rows come in: each a heading with the box of its rows.
#[derive(Default)]
pub struct Sections {
    done: Vec<Retained<NSView>>,
    rows: Vec<Row>,
}

impl Sections {
    /// Adds `row`, in a new section when `heading` titles one.
    pub fn add(&mut self, mtm: MainThreadMarker, title: Option<&str>, row: Row) {
        if let Some(title) = title {
            self.close(mtm);
            self.done.push(heading(mtm, title));
        }
        self.rows.push(row);
    }

    fn close(&mut self, mtm: MainThreadMarker) {
        let rows = std::mem::take(&mut self.rows);
        if !rows.is_empty() {
            self.done.push(grid(mtm, &rows));
        }
    }

    pub fn views(mut self, mtm: MainThreadMarker) -> Vec<Retained<NSView>> {
        self.close(mtm);
        self.done
    }
}

/// The column of a group's rows, empty, for [`fill`] and [`boxed`].
pub fn rows_stack(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let group = build::column(mtm, ide_ui_common::style::space::NONE, &[]);
    group.setAlignment(NSLayoutAttribute::CenterX);
    group.setIdentifier(Some(&ns(GROUP)));
    group
}

/// `content` in a group's rounded box, as wide as every group.
pub fn boxed(mtm: MainThreadMarker, content: &NSView) -> Retained<NSBox> {
    let frame = group_frame(mtm, content);
    frame.widthAnchor().constraintEqualToConstant(WIDTH).setActive(true);
    frame
}

/// A grouped form in a resizable document. The enclosing stack supplies the width.
pub fn flexible_grid(mtm: MainThreadMarker, rows: &[Row]) -> Retained<NSView> {
    let group = rows_stack(mtm);
    fill_rows(&group, rows, true);
    group_frame(mtm, &group).into_super()
}

/// [`flexible_grid`] whose titles and details take the width their row leaves them and wrap there.
pub fn wrapping_grid(mtm: MainThreadMarker, rows: &[Row]) -> Retained<NSView> {
    let grid = flexible_grid(mtm, rows);
    for text in rows.iter().flat_map(|row| [&row.title, &row.detail]).flatten() {
        let mut line = superview(text);
        while let Some(view) = line.take_if(|view| !has_id(view, LINE)) {
            line = superview(&view);
        }
        let Some(line) = line else { continue };
        wrap_at_own_width(text);
        let wide = text.widthAnchor().constraintEqualToAnchor(&line.widthAnchor());
        // Weaker than the controls' resistance, so the text gets what they leave.
        wide.setPriority(500.0);
        wide.setActive(true);
    }
    grid
}

/// Has the label `text` break its lines at the width its constraints give it.
pub fn wrap_at_own_width(text: &NSTextField) {
    text.setPreferredMaxLayoutWidth(ide_ui_common::style::space::NONE);
    text.setContentCompressionResistancePriority_forOrientation(1.0, NSLayoutConstraintOrientation::Horizontal);
}

fn group_frame(mtm: MainThreadMarker, content: &NSView) -> Retained<NSBox> {
    ide_ui_agent::framed(
        mtm,
        content,
        &NSColor::clearColor(),
        Some(&paint::fill()),
        RADIUS,
        build::even_insets(0.0),
    )
}

/// A line between two rows of a group, short of its edges.
pub fn separator(mtm: MainThreadMarker) -> Retained<NSView> {
    let rule = build::line(mtm);
    rule.widthAnchor()
        .constraintEqualToConstant(WIDTH - 2.0 * PADDING)
        .setActive(true);
    rule.into_super()
}

/// Lays `rows` out in `group`, an empty column of [`rows_stack`], with a line between each two.
pub fn fill(group: &NSStackView, rows: &[Row]) {
    fill_rows(group, rows, false);
}

fn fill_rows(group: &NSStackView, rows: &[Row], flexible: bool) {
    let mtm = group.mtm();
    let mut last: Option<Retained<NSStackView>> = None;
    for row in rows {
        if row.under
            && let Some(view) = &last
        {
            add_under(view, &row.content);
            continue;
        }
        if last.is_some() && flexible {
            let rule = build::line(mtm);
            group.addArrangedSubview(&rule);
            rule.widthAnchor()
                .constraintEqualToAnchor_constant(&group.widthAnchor(), -2.0 * PADDING)
                .setActive(true);
        } else if last.is_some() {
            group.addArrangedSubview(&separator(mtm));
        }
        let view = row_view(mtm, row);
        group.addArrangedSubview(&view);
        view.widthAnchor()
            .constraintEqualToAnchor(&group.widthAnchor())
            .setActive(true);
        last = Some(view);
    }
    separate(group);
}

/// A row's view: its title and control on a line, and what goes under them below.
fn row_view(mtm: MainThreadMarker, row: &Row) -> Retained<NSStackView> {
    let line = NSView::new(mtm);
    line.setIdentifier(Some(&ns(LINE)));
    let content = &row.content;
    line.addSubview(content);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    let mut constraints = vec![
        content.trailingAnchor().constraintEqualToAnchor(&line.trailingAnchor()),
        content
            .topAnchor()
            .constraintGreaterThanOrEqualToAnchor(&line.topAnchor()),
        content
            .bottomAnchor()
            .constraintLessThanOrEqualToAnchor(&line.bottomAnchor()),
    ];
    match &row.title {
        Some(title) => constraints.extend(titled(&line, row, title)),
        None => constraints.push(
            content
                .leadingAnchor()
                .constraintGreaterThanOrEqualToAnchor(&line.leadingAnchor()),
        ),
    }
    // The line is as tall as the taller of its title and control, which the constraints above only bound.
    let tight = line.heightAnchor().constraintEqualToConstant(0.0);
    tight.setPriority(50.0);
    constraints.push(tight);
    constraints.push(line.heightAnchor().constraintGreaterThanOrEqualToConstant(LINE_HEIGHT));
    let middle = content.centerYAnchor().constraintEqualToAnchor(&line.centerYAnchor());
    // Below `tight`, or a text beside a title of several lines would make the line taller to stay in its middle.
    middle.setPriority(40.0);
    constraints.push(middle);
    activate(constraints);
    let view = build::column(mtm, LINE_GAP, &[&line]);
    view.setEdgeInsets(build::insets(INSET, PADDING, INSET, PADDING));
    view.setIdentifier(Some(&ns(ROW)));
    line.widthAnchor()
        .constraintEqualToAnchor_constant(&view.widthAnchor(), -2.0 * PADDING)
        .setActive(true);
    view
}

/// What places a row's title on `line`, at the leading edge and level with the row's baseline view.
fn titled(line: &NSView, row: &Row, title: &NSTextField) -> Vec<Retained<objc2_app_kit::NSLayoutConstraint>> {
    let content = &row.content;
    let before = row
        .before
        .as_ref()
        .map_or(0.0, |view| view.fittingSize().width + ide_ui_common::style::space::M);
    let room = TEXT - COLUMN_GAP - before - content.fittingSize().width;
    title.setPreferredMaxLayoutWidth(room.max(120.0));
    let left: Retained<NSView> = match &row.detail {
        Some(detail) => {
            detail.setPreferredMaxLayoutWidth(room.max(120.0));
            build::column(line.mtm(), ide_ui_common::style::space::XXS, &[title, detail]).into_super()
        }
        None => title.retain().into_super().into_super(),
    };
    let left = match &row.before {
        Some(before) => build::row(line.mtm(), ide_ui_common::style::space::M, &[before, &left]).into_super(),
        None => left,
    };
    line.addSubview(&left);
    left.setTranslatesAutoresizingMaskIntoConstraints(false);
    let baseline = &row.baseline;
    let level = if row.detail.is_none() && row.before.is_none() && has_text(baseline) {
        title
            .firstBaselineAnchor()
            .constraintEqualToAnchor(&baseline.firstBaselineAnchor())
    } else {
        left.centerYAnchor().constraintEqualToAnchor(&baseline.centerYAnchor())
    };
    vec![
        left.leadingAnchor().constraintEqualToAnchor(&line.leadingAnchor()),
        left.topAnchor().constraintGreaterThanOrEqualToAnchor(&line.topAnchor()),
        left.bottomAnchor()
            .constraintLessThanOrEqualToAnchor(&line.bottomAnchor()),
        content
            .leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor_constant(&left.trailingAnchor(), COLUMN_GAP),
        level,
    ]
}

/// Whether `view` shows a line of text a title can stand level with.
fn has_text(view: &NSView) -> bool {
    view.downcast_ref::<NSTextField>().is_some() || view.downcast_ref::<NSButton>().is_some()
}

/// Whether `view` is a text rather than a control.
fn is_text(view: &NSView) -> bool {
    view.downcast_ref::<NSTextField>()
        .is_some_and(|field| !field.isEditable())
}

/// Puts `view` under the line of `row`: a text at the leading edge, anything else at the trailing one.
fn add_under(row: &NSStackView, view: &NSView) {
    if is_text(view) {
        row.addArrangedSubview(view);
        return;
    }
    let holder = NSView::new(row.mtm());
    holder.setIdentifier(Some(&ns(EXTRA)));
    holder.addSubview(view);
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        view.trailingAnchor().constraintEqualToAnchor(&holder.trailingAnchor()),
        view.leadingAnchor()
            .constraintGreaterThanOrEqualToAnchor(&holder.leadingAnchor()),
        view.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        view.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    holder.setHidden(view.isHidden());
    row.addArrangedSubview(&holder);
    holder
        .widthAnchor()
        .constraintEqualToAnchor_constant(&row.widthAnchor(), -2.0 * PADDING)
        .setActive(true);
}

/// Moves `text` under the group's row that `control` stands in.
pub fn place_under(control: &NSView, text: &NSView) {
    let mut at = superview(control);
    while let Some(view) = at {
        if has_id(&view, ROW)
            && let Some(row) = view.downcast_ref::<NSStackView>()
        {
            text.removeFromSuperview();
            row.addArrangedSubview(text);
            return;
        }
        at = superview(&view);
    }
}

fn has_id(view: &NSView, id: &str) -> bool {
    view.identifier().is_some_and(|own| own.to_string() == id)
}

fn superview(view: &NSView) -> Option<Retained<NSView>> {
    // SAFETY: Asking a view for its superview on the main thread, where views live.
    unsafe { view.superview() }
}

/// Shows the lines of `group` only between two shown rows, and its box only while it shows a row.
fn separate(group: &NSStackView) {
    let views: Vec<Retained<NSView>> = group.arrangedSubviews().iter().collect();
    let mut row_before = false;
    for (n, view) in views.iter().enumerate() {
        if has_id(view, ROW) {
            row_before |= !view.isHidden();
            continue;
        }
        let row_after = views.get(n + 1).is_some_and(|next| !next.isHidden());
        view.setHidden(!(row_before && row_after));
    }
    let frame = superview(group)
        .and_then(|inner| superview(&inner))
        .filter(|frame| frame.downcast_ref::<NSBox>().is_some());
    if let Some(frame) = frame
        && frame.isHidden() == row_before
    {
        frame.setHidden(!row_before);
        if let Some(stack) = superview(&frame).and_then(|parent| parent.downcast::<NSStackView>().ok()) {
            space(&stack);
        }
    }
}

/// Shows or hides `view` and, when it is the control of a group's row, the row; under a row, what follows closes
/// up; in a [`stack`], the room before the next heading stays the same.
pub fn show(view: &NSView, shown: bool) {
    view.setHidden(!shown);
    let Some(parent) = superview(view) else { return };
    if has_id(&parent, EXTRA) {
        parent.setHidden(!shown);
    } else if has_id(&parent, LINE) {
        let Some(row) = superview(&parent) else { return };
        row.setHidden(!shown);
        if let Some(group) = superview(&row).and_then(|group| group.downcast::<NSStackView>().ok()) {
            separate(&group);
        }
    } else if !has_id(&parent, ROW)
        && let Some(stack) = parent.downcast_ref::<NSStackView>()
    {
        space(stack);
    }
}

/// The views one under another as a page's sections: close together, with room before each heading.
pub fn stack(mtm: MainThreadMarker, views: &[Retained<NSView>]) -> Retained<NSStackView> {
    let views: Vec<&NSView> = views.iter().map(|view| &**view).collect();
    let stack = build::column(mtm, GAP, &views);
    space(&stack);
    stack
}

/// An empty [`stack`] for sections of their own inside another stack, which keeps the room of a heading before it.
pub fn sections(mtm: MainThreadMarker) -> Retained<NSStackView> {
    let sections = stack(mtm, &[]);
    sections.setIdentifier(Some(&ns(SECTIONS)));
    sections
}

/// Sets the room between the shown views of `stack`, whose hidden ones take no room and keep none after them.
fn space(stack: &NSStackView) {
    let shown: Vec<Retained<NSView>> = stack
        .arrangedSubviews()
        .iter()
        .filter(|view| !view.isHidden())
        .collect();
    for (before, view) in shown.iter().zip(shown.iter().skip(1)) {
        let room = if has_id(before, HEADING) {
            AFTER_HEADING
        } else if has_id(view, HEADING) || has_id(view, SECTIONS) {
            BEFORE_HEADING
        } else {
            GAP
        };
        ide_ui_common::scale::set_room_after(stack, room, before);
    }
    ide_ui_common::list_bar::attach(stack);
}

/// `content` at the trailing edge of a view as wide as the page's groups.
pub fn trailing(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let holder = NSView::new(mtm);
    holder.addSubview(content);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        holder.widthAnchor().constraintEqualToConstant(WIDTH),
        content
            .trailingAnchor()
            .constraintEqualToAnchor(&holder.trailingAnchor()),
        content.topAnchor().constraintEqualToAnchor(&holder.topAnchor()),
        content.bottomAnchor().constraintEqualToAnchor(&holder.bottomAnchor()),
    ]);
    holder
}

/// `content` with the page's margins around it, as wide as every page.
pub fn page(mtm: MainThreadMarker, content: &NSView) -> Retained<NSView> {
    let view = NSView::new(mtm);
    view.addSubview(content);
    content.setTranslatesAutoresizingMaskIntoConstraints(false);
    activate([
        content
            .leadingAnchor()
            .constraintEqualToAnchor_constant(&view.leadingAnchor(), MARGIN),
        content
            .trailingAnchor()
            .constraintLessThanOrEqualToAnchor_constant(&view.trailingAnchor(), -MARGIN),
        content
            .topAnchor()
            .constraintEqualToAnchor_constant(&view.topAnchor(), TOP),
        content
            .bottomAnchor()
            .constraintEqualToAnchor_constant(&view.bottomAnchor(), -MARGIN),
        view.widthAnchor()
            .constraintGreaterThanOrEqualToConstant(WIDTH + 2.0 * MARGIN),
    ]);
    view
}

/// Dollars with two decimals, written with a decimal comma where the user's locale writes one; the fields read both.
pub fn dollars(value: f64) -> String {
    dollars_with(value, &NSLocale::currentLocale().decimalSeparator().to_string())
}

fn dollars_with(value: f64, separator: &str) -> String {
    let text = format!("{value:.2}");
    if separator == "," { text.replace('.', ",") } else { text }
}

/// A section's heading and the note under it.
pub fn section(mtm: MainThreadMarker, title: &str, text: &str) -> Vec<Retained<NSView>> {
    vec![heading(mtm, title), note(mtm, text)]
}

#[cfg(test)]
mod tests {
    use super::{dollars_with, plain};

    #[test]
    fn dollars_take_the_decimal_comma_of_a_locale_that_writes_one() {
        assert_eq!(dollars_with(1.5, ","), "1,50");
        assert_eq!(dollars_with(1.5, "."), "1.50");
        assert_eq!(dollars_with(2.0, "\u{66b}"), "2.00");
        assert_eq!(
            ide_ui_factory::model::settings::read_dollars(&dollars_with(4.5, ",")),
            Ok(Some(4.5))
        );
    }

    #[test]
    fn titles_lose_the_colon_of_every_language() {
        assert_eq!(plain("Modell:"), "Modell");
        assert_eq!(plain("Modèle\u{a0}:"), "Modèle");
        assert_eq!(plain("モデル："), "モデル");
        assert_eq!(plain("Agenten"), "Agenten");
    }

    #[test]
    fn only_a_trailing_colon_goes_and_only_one() {
        assert_eq!(plain("Modell:  "), "Modell");
        assert_eq!(plain("Zeit: 10:30"), "Zeit: 10:30");
        assert_eq!(plain("Modell::"), "Modell:");
        assert_eq!(plain(":"), "");
        assert_eq!(plain(""), "");
    }

    #[test]
    fn dollars_round_to_cents() {
        assert_eq!(dollars_with(0.0, "."), "0.00");
        assert_eq!(dollars_with(2.999, "."), "3.00");
        assert_eq!(dollars_with(1234.5, ","), "1234,50");
    }
}
