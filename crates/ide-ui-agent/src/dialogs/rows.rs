//! The pieces an overlay's list is made of, the same in every overlay: a section's head, a name with its
//! value, a line of text, a waiting line, and buttons whose action the open overlay keeps.

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{
    NSAccessibility, NSButton, NSColor, NSLayoutAttribute, NSPopUpButton, NSStackView, NSTextField,
    NSUserInterfaceItemIdentification, NSUserInterfaceLayoutOrientation, NSView,
};
use splat_i18n::t;

use super::Open;
use crate::tab::AgentTab;
use crate::ui;
use ide_ui_common::alert::{self, Alert, Role};

/// The width of the name column of name-and-value rows.
const NAME_WIDTH: f64 = 150.0;
/// The width a wrapping text gets in the card.
pub(crate) const TEXT_WIDTH: f64 = 500.0;
/// How wide the text of a row with one button beside it wraps.
pub(crate) const BESIDE_ONE: f64 = 380.0;
/// How wide the text of a row with two buttons beside it wraps.
pub(crate) const BESIDE_TWO: f64 = 290.0;
/// How wide a value in the value column wraps.
pub(crate) const VALUE_WIDTH: f64 = TEXT_WIDTH - NAME_WIDTH;

/// The identifier of a head over rows, by which the search tells it from them.
pub(super) const HEADING: &str = "IDEOverlayHeading";

pub(crate) fn section(mtm: MainThreadMarker, title: &str) -> Retained<NSView> {
    set_apart(mtm, &ide_ui_common::util::section_label(mtm, title))
}

/// A head over the rows below it that keeps its case, for identifiers the capitals of `section` would garble.
pub(crate) fn heading(mtm: MainThreadMarker, title: &str) -> Retained<NSView> {
    set_apart(
        mtm,
        &ui::label(mtm, title, &crate::style::bold(12.0), &NSColor::secondaryLabelColor()),
    )
}

/// `label` with room above, so it belongs to the rows below it.
fn set_apart(mtm: MainThreadMarker, label: &NSTextField) -> Retained<NSView> {
    let column = ui::column(mtm, 0.0, &[label]);
    column.setEdgeInsets(ui::insets(8.0, 0.0, 0.0, 0.0));
    column.setIdentifier(Some(&ide_ui_common::util::ns(HEADING)));
    ui::view(&column)
}

/// A row whose first view may run over several lines, with every view at its top.
pub(crate) fn beside(mtm: MainThreadMarker, views: &[&NSView]) -> Retained<NSView> {
    let row = ui::row(mtm, 8.0, views);
    row.setAlignment(NSLayoutAttribute::Top);
    ui::view(&row)
}

/// A row with `name` and its `value`; without a name the value is a sentence across the row.
pub(crate) fn pair(mtm: MainThreadMarker, name: Option<&str>, value: &str) -> Retained<NSView> {
    let value_view = ui::wrapping(
        mtm,
        value,
        &crate::style::body(),
        &NSColor::labelColor(),
        TEXT_WIDTH - NAME_WIDTH,
    );
    let Some(name) = name else {
        return crate::ui::view(&value_view);
    };
    let name_view = name_label(mtm, name);
    beside(mtm, &[&name_view, &value_view])
}

/// The name of a name-and-value row, wrapping in its column rather than cut short.
fn name_label(mtm: MainThreadMarker, name: &str) -> Retained<NSTextField> {
    let view = ui::wrapping(
        mtm,
        name,
        &crate::style::body(),
        &NSColor::secondaryLabelColor(),
        NAME_WIDTH,
    );
    ui::fixed_width(&view, NAME_WIDTH);
    view
}

/// A line of text in the secondary colour.
pub(crate) fn text(mtm: MainThreadMarker, text: &str) -> Retained<NSView> {
    let view = ui::wrapping(
        mtm,
        text,
        &crate::style::body(),
        &NSColor::secondaryLabelColor(),
        TEXT_WIDTH,
    );
    crate::ui::view(&view)
}

/// An agent's answer, its Markdown rendered.
pub(crate) fn answer(mtm: MainThreadMarker, markdown: &str) -> Retained<NSView> {
    let view = ui::wrapping(mtm, "", &crate::style::body(), &NSColor::labelColor(), TEXT_WIDTH);
    let tone = crate::markdown::Tone::Primary;
    view.setAttributedStringValue(&crate::markdown::render(mtm, markdown, crate::style::BODY, tone));
    crate::ui::view(&view)
}

/// A spinner and "Lädt …", while an answer is on its way.
pub(crate) fn waiting(mtm: MainThreadMarker) -> Retained<NSView> {
    let spinner = ui::spinner(mtm);
    let label = ui::label(mtm, t("Lädt …"), &crate::style::body(), &NSColor::secondaryLabelColor());
    crate::ui::view(&ui::row(mtm, 8.0, &[&spinner, &label]))
}

/// A button titled `title` that runs `act` on the tab.
pub(crate) fn button(
    mtm: MainThreadMarker,
    open: &Open,
    title: &str,
    act: impl Fn(&AgentTab) + 'static,
) -> Retained<NSButton> {
    let tag = open.action(act);
    ui::button(mtm, title, open.frame.target(), objc2::sel!(ideDialogAction:), tag)
}

/// Makes `button` the one Return presses in a form.
pub(crate) fn confirms(button: &NSButton) {
    button.setKeyEquivalent(&ide_ui_common::util::ns("\r"));
}

/// Shows `why` where the list was, for an answer that did not come; with "Im Terminal öffnen" when the agent's CLI
/// could do it in the terminal.
pub(crate) fn failed(tab: &AgentTab, open: &Open, why: &str) {
    let mtm = tab.mtm;
    open.frame.set_rows(&[text(mtm, why)]);
    let Some(cli) = crate::dialogs::cli_of(tab) else {
        return open.frame.set_buttons(&[]);
    };
    let terminal = button(mtm, open, t("Im Terminal öffnen"), move |tab| {
        crate::dialogs::open_terminal(tab, cli);
    });
    open.frame.set_buttons(&[crate::ui::view(&terminal)]);
}

/// Shows `why` where the list was, for what the agent does not have in the terminal either.
pub(crate) fn refused(open: &Open, mtm: MainThreadMarker, why: &str) {
    open.frame.set_rows(&[text(mtm, why)]);
    open.frame.set_buttons(&[]);
}

/// Greys `control` out with `why` as its tooltip when the agent cannot do its action.
pub(crate) fn block(control: &objc2_app_kit::NSControl, why: super::model::Blocked) {
    if let Some(why) = why {
        control.setEnabled(false);
        control.setToolTip(Some(&ide_ui_common::util::ns(why)));
    }
}

/// A switch that runs `act` with its new state, greyed with `blocked`'s reason when the agent cannot.
pub(crate) fn switch(
    mtm: MainThreadMarker,
    open: &Open,
    on: bool,
    label: &str,
    blocked: super::model::Blocked,
    act: impl Fn(&AgentTab, bool) + 'static,
) -> Retained<objc2_app_kit::NSSwitch> {
    let switch = objc2_app_kit::NSSwitch::new(mtm);
    switch.setState(if on { 1 } else { 0 });
    switch.setControlSize(objc2_app_kit::NSControlSize::Small);
    ide_ui_common::util::set_label(&switch, Some(label));
    let read = switch.clone();
    let tag = open.action(move |tab| act(tab, read.state() != 0));
    ide_ui_common::util::set_action(&switch, open.frame.target(), objc2::sel!(ideDialogAction:));
    switch.setTag(tag);
    block(&switch, blocked);
    switch
}

/// A text field kept under `key`, for the form's values.
pub(crate) fn field(mtm: MainThreadMarker, open: &Open, key: &'static str, placeholder: &str) -> Retained<NSView> {
    field_with(mtm, open, key, placeholder, "")
}

/// `field` holding `text` before the user types.
pub(crate) fn field_with(
    mtm: MainThreadMarker,
    open: &Open,
    key: &'static str,
    placeholder: &str,
    text: &str,
) -> Retained<NSView> {
    let field = objc2_app_kit::NSTextField::new(mtm);
    field.setPlaceholderString(Some(&ide_ui_common::util::ns(placeholder)));
    ide_ui_common::util::set_label(&field, Some(placeholder));
    field.setTranslatesAutoresizingMaskIntoConstraints(false);
    field.setStringValue(&ide_ui_common::util::ns(text));
    open.keep_field(key, &field);
    ui::view(&field)
}

/// A pop-up of `items` kept under `key`; an item with a reason is greyed out with it.
pub(crate) fn choice(
    mtm: MainThreadMarker,
    open: &Open,
    key: &'static str,
    label: &str,
    items: &[(&str, super::model::Blocked)],
) -> Retained<NSView> {
    let popup = objc2_app_kit::NSPopUpButton::new(mtm);
    popup.setAutoenablesItems(false);
    for (title, blocked) in items {
        popup.addItemWithTitle(&ide_ui_common::util::ns(title));
        if let (Some(why), Some(item)) = (blocked, popup.lastItem()) {
            item.setEnabled(false);
            item.setToolTip(Some(&ide_ui_common::util::ns(why)));
        }
    }
    ide_ui_common::util::set_label(&popup, Some(label));
    open.keep_field(key, &popup);
    ui::view(&popup)
}

/// Shows of `groups` only the rows of the group the pop-up `choice` stands at, now and whenever the user picks
/// another; a group may name the same row as another.
pub(crate) fn show_chosen(open: &Open, choice: &NSView, groups: Vec<Vec<Retained<NSView>>>) {
    let object: &objc2::runtime::AnyObject = choice;
    let Some(popup) = object.downcast_ref::<NSPopUpButton>() else {
        return;
    };
    let read = objc2::Message::retain(popup);
    let show = move || {
        let chosen = usize::try_from(read.indexOfSelectedItem()).unwrap_or(0);
        for row in groups.iter().flatten() {
            row.setHidden(true);
        }
        for row in groups.get(chosen).into_iter().flatten() {
            row.setHidden(false);
        }
    };
    show();
    let tag = open.action(move |_| show());
    ide_ui_common::util::set_action(popup, open.frame.target(), objc2::sel!(ideDialogAction:));
    popup.setTag(tag);
}

/// Selects the item `index` of the pop-up `choice`.
pub(crate) fn select(choice: &NSView, index: usize) {
    let object: &objc2::runtime::AnyObject = choice;
    if let Some(popup) = object.downcast_ref::<NSPopUpButton>() {
        popup.selectItemAtIndex(isize::try_from(index).unwrap_or(0));
    }
}

/// Enables `apply` only while the pop-up `choice` stands at another item than now.
pub(crate) fn enable_on_change(open: &Open, choice: &NSView, apply: &objc2_app_kit::NSButton) {
    let object: &objc2::runtime::AnyObject = choice;
    let Some(popup) = object.downcast_ref::<NSPopUpButton>() else {
        return;
    };
    let before = popup.indexOfSelectedItem();
    apply.setEnabled(false);
    let (read, apply) = (objc2::Message::retain(popup), objc2::Message::retain(apply));
    let tag = open.action(move |_| apply.setEnabled(read.indexOfSelectedItem() != before));
    ide_ui_common::util::set_action(popup, open.frame.target(), objc2::sel!(ideDialogAction:));
    popup.setTag(tag);
}

/// A name and its control on one row, the name in the name column.
pub(crate) fn labelled(mtm: MainThreadMarker, name: &str, control: &NSView) -> Retained<NSView> {
    let name_view = name_label(mtm, name);
    control.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Horizontal);
    let row = ui::row(mtm, 8.0, &[&name_view, control]);
    let object: &objc2::runtime::AnyObject = control;
    let one_line = object
        .downcast_ref::<NSStackView>()
        .map(|stack| stack.orientation() == NSUserInterfaceLayoutOrientation::Horizontal);
    row.setAlignment(match one_line {
        None => NSLayoutAttribute::FirstBaseline,
        Some(true) => NSLayoutAttribute::CenterY,
        Some(false) => NSLayoutAttribute::Top,
    });
    ui::view(&row)
}

/// A dot in `colour` before a row, telling its state.
pub(crate) fn dot(mtm: MainThreadMarker, colour: &NSColor, state: &str) -> Retained<NSView> {
    let icon = ui::icon(mtm, "circle.fill", state, 8.0, colour);
    icon.setAccessibilityElement(true);
    icon.setAccessibilityLabel(Some(&ide_ui_common::util::ns(state)));
    // As tall as a line of the title, so the dot stands beside its first line.
    let holder = NSView::new(mtm);
    ui::fixed_height(&holder, 16.0);
    holder.addSubview(&icon);
    for edge in [
        icon.leadingAnchor().constraintEqualToAnchor(&holder.leadingAnchor()),
        icon.trailingAnchor().constraintEqualToAnchor(&holder.trailingAnchor()),
    ] {
        edge.setActive(true);
    }
    icon.centerYAnchor()
        .constraintEqualToAnchor(&holder.centerYAnchor())
        .setActive(true);
    ui::hug(&holder);
    holder
}

/// Asks on the window of `tab` whether to do what `question` says loses something, with `yes` and "Abbrechen"; `then`
/// runs once the user chose `yes`.
pub(crate) fn confirm(tab: &AgentTab, question: &str, yes: &str, then: impl FnOnce(&AgentTab) + 'static) {
    ask(tab, Alert::new(tab.mtm, question).button(yes, Role::Destructive), then);
}

/// `confirm` for what loses nothing, with `detail` below the question.
pub(crate) fn confirm_showing(
    tab: &AgentTab,
    question: &str,
    detail: &str,
    yes: &str,
    then: impl FnOnce(&AgentTab) + 'static,
) {
    let alert = Alert::new(tab.mtm, question).informative(detail);
    ask(tab, alert.button(yes, Role::Plain), then);
}

fn ask(tab: &AgentTab, alert: Alert, then: impl FnOnce(&AgentTab) + 'static) {
    let Some(window) = tab.root().window() else { return };
    let me = tab.me.borrow().clone();
    alert
        .button(t("Abbrechen"), Role::Plain)
        .sheet(&window, move |response| {
            if let (true, Some(tab)) = (alert::first(response), me.upgrade()) {
                then(&tab);
            }
        });
}

/// How many lines of a text a row of a list shows.
const ENTRY_LINES: isize = 3;

/// A title over smaller detail lines, all wrapping at `width` so none is cut short.
pub(crate) fn lines(mtm: MainThreadMarker, width: f64, title: &str, bold: bool, details: &[&str]) -> Retained<NSView> {
    texts(mtm, width, title, bold, details, 0)
}

/// `lines` for a row of a list: a text of more than a few lines is cut, and its tooltip has all of it.
pub(crate) fn entry(mtm: MainThreadMarker, width: f64, title: &str, bold: bool, details: &[&str]) -> Retained<NSView> {
    texts(mtm, width, title, bold, details, ENTRY_LINES)
}

/// A title over detail lines, each of at most `most` lines; 0 for all.
fn texts(
    mtm: MainThreadMarker,
    width: f64,
    title: &str,
    bold: bool,
    details: &[&str],
    most: isize,
) -> Retained<NSView> {
    let limited = |view: Retained<NSTextField>, text: &str| {
        view.setMaximumNumberOfLines(most);
        if let (true, Some(cell)) = (most > 0, view.cell()) {
            cell.setTruncatesLastVisibleLine(true);
            // Only what may be cut gets a tooltip: about 45 characters fit on a line of the narrowest rows.
            if text.chars().count() > 120 {
                view.setToolTip(Some(&ide_ui_common::util::ns(text)));
            }
        }
        ui::view(&view)
    };
    let font = if bold {
        crate::style::bold(13.0)
    } else {
        crate::style::body()
    };
    let mut views = vec![limited(
        ui::wrapping(mtm, title, &font, &NSColor::labelColor(), width),
        title,
    )];
    for detail in details.iter().filter(|d| !d.is_empty()) {
        let line = ui::wrapping(
            mtm,
            detail,
            &crate::style::small(),
            &NSColor::secondaryLabelColor(),
            width,
        );
        views.push(limited(line, detail));
    }
    let refs: Vec<&NSView> = views.iter().map(|v| &**v).collect();
    let column = ui::column(mtm, 2.0, &refs);
    ui::fixed_width(&column, width);
    ui::view(&column)
}
