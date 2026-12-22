//! The self-test's one way into a window's debugger: what it shows as plain data, and actions that run the code its
//! controls run.

use std::path::{Path, PathBuf};

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::rc::Retained;
use objc2_app_kit::{NSMenu, NSOutlineView, NSView, NSWindow};
use objc2_foundation::NSRect;

pub use crate::model::Command;
use crate::model::breakpoints::Look;
use crate::model::variables::Path as VariablePath;
use crate::panel::DebugPanel;
use ide_ui_common::workspace_host::AsWorkspace;

/// What the debugger of a window shows.
#[derive(Debug, Default)]
pub struct Seen {
    /// Whether each control of the title row is enabled, in the order of `Command::CONTROLS`.
    pub controls: Vec<bool>,
    /// Each breakpoint's file, line from 0 and whether it is enabled.
    pub breakpoints: Vec<(PathBuf, usize, bool)>,
    /// The breakpoints a running session's adapter could not set: file and line from 0.
    pub unverified: Vec<(PathBuf, usize)>,
    /// The exception filters the list offers, by id.
    pub filters: Vec<String>,
    /// Each session's name and how it stands.
    pub sessions: Vec<(String, String)>,
    /// The frames of the stopped thread, innermost first.
    pub frames: Vec<String>,
    /// The paused place, line from 0.
    pub paused: Option<(PathBuf, usize)>,
    /// The innermost scope's variables with their values.
    pub locals: Vec<(String, String)>,
    /// Each watch expression and its value or error.
    pub watches: Vec<(String, Option<String>)>,
    /// Each console's title, text, and whether it takes input.
    pub consoles: Vec<(String, String, bool)>,
    /// The titles the configurations' popup offers.
    pub configurations: Vec<String>,
}

/// The debugger of `controller`'s window, showing everything its model holds.
pub(crate) fn of(controller: &(impl AsWorkspace + ?Sized)) -> Option<Retained<DebugPanel>> {
    let panel = crate::host::state().panels.of(controller.as_workspace())?;
    panel.flush();
    Some(panel)
}

/// What the self-test reads from the debugger panel of `controller`'s window.
pub fn seen(controller: &(impl AsWorkspace + ?Sized)) -> Option<Seen> {
    let panel = of(controller)?;
    let ui = panel.ui();
    let model = panel.read();
    let paused_frames = model
        .current()
        .and_then(|s| s.thread(s.paused_thread()?))
        .and_then(|t| t.frames.clone())
        .unwrap_or_default();
    let consoles = panel.ivars().links.borrow().consoles.clone();
    Some(Seen {
        controls: ui.controls.iter().map(|b| b.isEnabled()).collect(),
        breakpoints: model
            .breakpoints
            .all()
            .iter()
            .map(|b| (b.path.clone(), b.line, b.enabled))
            .collect(),
        unverified: model
            .breakpoints
            .all()
            .iter()
            .filter(|b| model.breakpoints.look(&b.path, b.line) == Some(Look::Unverified))
            .map(|b| (b.path.clone(), b.line))
            .collect(),
        filters: model.filters.iter().map(|f| f.id.clone()).collect(),
        sessions: model
            .sessions
            .iter()
            .map(|s| (s.name.clone(), crate::rows::phase_words(s)))
            .collect(),
        frames: paused_frames.iter().map(|f| f.name.clone()).collect(),
        paused: model.paused_at().and_then(|f| Some((f.path.clone()?, f.line))),
        locals: model.variables.locals(),
        watches: model
            .variables
            .watches
            .iter()
            .map(|w| {
                let value = w.value.as_ref().map(|v| match v {
                    Ok(node) => node.value.clone(),
                    Err(error) => format!("error: {error}"),
                });
                (w.expression.clone(), value)
            })
            .collect(),
        consoles: consoles
            .iter()
            .map(|c| (c.title.borrow().clone(), c.shown_text(), c.takes_input()))
            .collect(),
        configurations: ui.configurations.itemTitles().iter().map(|t| t.to_string()).collect(),
    })
}

/// Starts a session on the scripted adapter `script`, as the start button starts one on a real adapter.
pub fn start_fake(controller: &(impl AsWorkspace + ?Sized), script: ide_dap::fake::Script) {
    let Some(panel) = of(controller) else { return };
    let config = script.launch_config();
    let name = script
        .path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    panel.launch(
        name,
        crate::model::session::Origin::Launched,
        move |setup, _, _, events| {
            ide_dap::Session::start(
                ide_process::Supervisor::global(),
                ide_dap::Adapter::fake(script),
                config,
                setup,
                events,
            )
            .map_err(|e| ide_core::explain::Explained(e.to_string()))
        },
    );
    panel.adapter_asked();
}

/// Runs `command` in the debugger panel as its button or menu item would.
pub fn run(controller: &(impl AsWorkspace + ?Sized), command: Command) {
    if let Some(panel) = of(controller) {
        panel.run_command(command);
    }
}

/// Sets a breakpoint at `line` of `path`, or removes the one there.
pub fn toggle_breakpoint(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize) {
    if let Some(panel) = of(controller) {
        panel.toggle_breakpoint(path, line);
    }
}

/// Enables or disables the breakpoint at `line` of `path`.
pub fn switch_breakpoint(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize, on: bool) {
    if let Some(panel) = of(controller) {
        panel.change_breakpoint(path, line, crate::model::breakpoints::Edit::Enable(on));
    }
}

/// Types `expression` into the inspector's field and presses Return.
pub fn add_watch(controller: &(impl AsWorkspace + ?Sized), expression: &str) {
    if let Some(panel) = of(controller) {
        let field = panel.ui().inspector.watch.clone();
        field.setStringValue(&ide_ui_common::util::ns(expression));
        panel.add_watch(&field.stringValue().to_string());
        field.setStringValue(&ide_ui_common::util::ns(""));
    }
}

/// Opens the inspector's row of the innermost scope's variable `name`, as a click on its triangle does.
pub fn open_variable(controller: &(impl AsWorkspace + ?Sized), name: &str) {
    let Some(panel) = of(controller) else { return };
    let scope = panel
        .read()
        .variables
        .scopes
        .as_ref()
        .and_then(|s| s.first().map(|s| s.name.clone()));
    let Some(scope) = scope else { return };
    let path = VariablePath::Scope(vec![scope, name.to_string()]);
    let item = panel.inspector_item(&crate::model::variables::Row::Node(path));
    // SAFETY: The item is one of the panel's row objects, which the inspector's list knows.
    unsafe { panel.ui().inspector.outline.expandItem(Some(&item)) };
}

/// The children of the innermost scope's variable `name`, once they came.
pub fn children_of(controller: &(impl AsWorkspace + ?Sized), name: &str) -> Vec<String> {
    let Some(panel) = of(controller) else { return Vec::new() };
    let model = panel.read();
    let Some(scope) = model
        .variables
        .scopes
        .as_ref()
        .and_then(|s| s.first().map(|s| s.name.clone()))
    else {
        return Vec::new();
    };
    let path = VariablePath::Scope(vec![scope, name.to_string()]);
    model
        .variables
        .children(Some(&path))
        .into_iter()
        .filter_map(|p| model.variables.node(&p).map(|n| format!("{} = {}", n.name, n.value)))
        .collect()
}

/// Types `expression` into the newest console and presses Return.
pub fn evaluate(controller: &(impl AsWorkspace + ?Sized), expression: &str) {
    let Some(panel) = of(controller) else { return };
    let console = panel.ivars().links.borrow().consoles.last().cloned();
    let Some(console) = console else { return };
    if let Some(asked) = console.ask(expression)
        && let Some(session) = console.session.get()
    {
        panel.evaluate_in_console(session, &asked);
    }
}

/// Whether the key focus of the panel's window lies in the panel's list.
pub fn list_has_focus(controller: &(impl AsWorkspace + ?Sized)) -> bool {
    let Some(panel) = of(controller) else { return false };
    let outline = &panel.ui().outline;
    outline
        .window()
        .and_then(|window| window.firstResponder())
        .and_then(|responder| responder.downcast::<NSView>().ok())
        .is_some_and(|focus| focus.isDescendantOf(outline))
}

/// Where the parts of the panel sit, in the page's coordinates, x from its leading edge and y from its top.
#[derive(Debug, Default)]
pub struct Layout {
    /// The first section's disclosure triangle: where it begins and ends.
    pub chevron: (f64, f64),
    /// Where the first section's title begins.
    pub section_title: f64,
    /// Where the text of the note below the first section begins.
    pub note: f64,
    /// The top of the configurations' popup.
    pub start_top: f64,
    pub list_top: f64,
}

/// The layout of the panel while its first section is open with nothing in it.
pub fn layout(controller: &(impl AsWorkspace + ?Sized)) -> Option<Layout> {
    let panel = of(controller)?;
    let ui = panel.ui();
    let page = &ui.page;
    page.layoutSubtreeIfNeeded();
    let outline = &ui.outline;
    let in_page = |view: &NSView| -> objc2_foundation::NSRect {
        let rect = view.convertRect_toView(view.bounds(), Some(page));
        if page.isFlipped() {
            rect
        } else {
            let top = page.bounds().size.height - (rect.origin.y + rect.size.height);
            objc2_foundation::NSRect::new(objc2_foundation::NSPoint::new(rect.origin.x, top), rect.size)
        }
    };
    let text_start = |row: isize| -> Option<f64> {
        let view = outline.viewAtColumn_row_makeIfNecessary(0, row, true)?;
        let field = view
            .subviews()
            .iter()
            .find(|sub| sub.downcast_ref::<objc2_app_kit::NSTextField>().is_some())?;
        Some(in_page(&field).origin.x)
    };
    // SAFETY: The outline class's own method for where its chevron stands, with its signature; the row exists.
    let chevron: objc2_foundation::NSRect = unsafe { objc2::msg_send![&**outline, ideDisclosureFrameAtRow: 0isize] };
    let chevron = outline.convertRect_toView(chevron, Some(page));
    let list = outline.enclosingScrollView()?;
    Some(Layout {
        chevron: (chevron.origin.x, chevron.origin.x + chevron.size.width),
        section_title: text_start(0)?,
        note: text_start(1)?,
        start_top: in_page(&ui.configurations).origin.y,
        list_top: in_page(&list).origin.y,
    })
}

/// Where the debugger's page in the window's inspector sits: the window it is in, if any, and its frame there.
pub fn inspector_place(controller: &(impl AsWorkspace + ?Sized)) -> Option<(Option<Retained<NSWindow>>, NSRect)> {
    let page = of(controller)?.ui().inspector.page.clone();
    Some((page.window(), page.convertRect_toView(page.bounds(), None)))
}

/// Whether `look` is drawn filled or outlined.
pub fn is_outlined(look: Option<Look>) -> bool {
    look == Some(Look::Disabled)
}

/// Gives the breakpoint at `line` of `path` the condition `condition`, as its context menu's sheet does.
pub fn set_condition(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize, condition: &str) {
    if let Some(panel) = of(controller) {
        panel.change_breakpoint(
            path,
            line,
            crate::model::breakpoints::Edit::Condition(Some(condition.to_string())),
        );
    }
}

pub fn condition(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize) -> Option<String> {
    of(controller)?.read().breakpoints.at(path, line)?.condition.clone()
}

/// The configuration menu's entries with whether each can be chosen, separators left out.
pub fn configuration_items(controller: &(impl AsWorkspace + ?Sized)) -> Vec<(String, bool)> {
    let Some(panel) = of(controller) else { return Vec::new() };
    let Some(menu) = panel.ui().configurations.menu() else {
        return Vec::new();
    };
    menu.itemArray()
        .iter()
        .filter(|item| !item.isSeparatorItem())
        .map(|item| (item.title().to_string(), item.isEnabled()))
        .collect()
}

/// Picks the configuration `title` in the menu and presses the start button, as the user does; whether it is there.
pub fn start_configuration(controller: &(impl AsWorkspace + ?Sized), title: &str) -> bool {
    let Some(panel) = of(controller) else { return false };
    let ui = panel.ui();
    let popup = &ui.configurations;
    popup.selectItemWithTitle(&ide_ui_common::util::ns(title));
    if popup.titleOfSelectedItem().is_none_or(|t| t.to_string() != title) {
        return false;
    }
    // SAFETY: The popup's action is the panel's `ideDebugChoose:`, which takes any sender.
    unsafe { popup.sendAction_to(popup.action(), popup.target().as_deref()) };
    // SAFETY: A click without a sender, as the button sends its own action.
    unsafe { ui.start.performClick(None) };
    true
}

/// The configuration the panel keeps as chosen, if its menu shows it once it read the configurations again.
pub fn chosen_configuration(controller: &(impl AsWorkspace + ?Sized)) -> Option<String> {
    let panel = of(controller)?;
    panel.load_configurations();
    let kept = panel.read().configuration.clone()?;
    let shown = panel.ui().configurations.titleOfSelectedItem()?.to_string();
    (kept == shown).then_some(kept)
}

/// Whether the panel waits for the user to pick a process.
pub fn is_picking(controller: &(impl AsWorkspace + ?Sized)) -> bool {
    of(controller).is_some_and(|p| p.ivars().links.borrow().picking.is_some())
}

/// Each exception filter with whether it is on.
pub fn filters(controller: &(impl AsWorkspace + ?Sized)) -> Vec<(String, bool)> {
    of(controller).map_or_else(Vec::new, |panel| {
        panel.read().filters.iter().map(|f| (f.id.clone(), f.enabled)).collect()
    })
}

/// The row of the panel's list that shows `key`, once the list holds it.
fn row(panel: &DebugPanel, key: &crate::model::rows::Key) -> Option<isize> {
    let item = panel.panel_item(key);
    // SAFETY: The item is one of the panel's row objects.
    let row = unsafe { panel.ui().outline.rowForItem(Some(&item)) };
    (row >= 0).then_some(row)
}

/// The row of the breakpoint at `line` of `path` in the panel's list.
pub fn breakpoint_row(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize) -> Option<isize> {
    let panel = of(controller)?;
    row(&panel, &crate::model::rows::Key::Breakpoint(path.to_path_buf(), line))
}

/// The row of the exception filter `id` in the panel's list.
pub fn filter_row(controller: &(impl AsWorkspace + ?Sized), id: &str) -> Option<isize> {
    let panel = of(controller)?;
    row(&panel, &crate::model::rows::Key::Filter(id.to_string()))
}

/// The row of the breakpoints' section heading.
pub fn breakpoints_section_row(controller: &(impl AsWorkspace + ?Sized)) -> Option<isize> {
    let key = crate::model::rows::Key::Section(crate::model::rows::Section::Breakpoints);
    let panel = of(controller)?;
    row(&panel, &key)
}

/// The row of frame `index` of the paused thread of the current session.
pub fn frame_row(controller: &(impl AsWorkspace + ?Sized), index: usize) -> Option<isize> {
    let panel = of(controller)?;
    let key = {
        let model = panel.read();
        let session = model.current()?;
        crate::model::rows::Key::Frame(session.id, session.paused_thread()?, index)
    };
    row(&panel, &key)
}

/// Clicks the checkbox in row `row` of the panel's list; whether the row has one.
pub fn click_switch(controller: &(impl AsWorkspace + ?Sized), row: isize) -> bool {
    let Some(panel) = of(controller) else { return false };
    let view = panel.ui().outline.viewAtColumn_row_makeIfNecessary(0, row, true);
    match view.and_then(|v| v.downcast::<objc2_app_kit::NSButton>().ok()) {
        Some(button) => {
            // SAFETY: A click without a sender, as the checkbox sends its own action.
            unsafe { button.performClick(None) };
            true
        }
        None => false,
    }
}

/// Whether row `row` of the panel's list stands open.
pub fn is_open(controller: &(impl AsWorkspace + ?Sized), row: isize) -> bool {
    let Some(panel) = of(controller) else { return false };
    let outline = &panel.ui().outline;
    let item = outline.itemAtRow(row);
    // SAFETY: The item came from this outline view.
    item.is_some_and(|item| unsafe { outline.isItemExpanded(Some(&item)) })
}

/// Return on row `row` of the panel's list.
pub fn activate(controller: &(impl AsWorkspace + ?Sized), row: isize) {
    if let Some(panel) = of(controller) {
        let outline = panel.ui().outline.clone();
        panel.activate_in(&outline, row);
    }
}

/// Selects row `row` of the panel's list, as a click does.
pub fn select_row(controller: &(impl AsWorkspace + ?Sized), row: isize) {
    if let Some(panel) = of(controller)
        && let Ok(index) = usize::try_from(row)
    {
        let set = objc2_foundation::NSIndexSet::indexSetWithIndex(index);
        panel.ui().outline.selectRowIndexes_byExtendingSelection(&set, false);
    }
}

/// The paused session's selected thread and frame.
pub fn selected_frame(controller: &(impl AsWorkspace + ?Sized)) -> Option<(i64, usize)> {
    let selection = of(controller)?.read().selected?;
    Some((selection.thread?, selection.frame))
}

/// Delete on row `row` of the panel's list, or of the inspector's; whether it removed something.
pub fn delete_row(controller: &(impl AsWorkspace + ?Sized), inspector: bool, row: isize) -> bool {
    let Some(panel) = of(controller) else { return false };
    let ui = panel.ui();
    let view = if inspector { &ui.inspector.outline } else { &ui.outline }.clone();
    panel.delete_in(&view, row)
}

/// The row of watch expression `index` in the inspector.
pub fn watch_row(controller: &(impl AsWorkspace + ?Sized), index: usize) -> Option<isize> {
    let panel = of(controller)?;
    let item = panel.inspector_item(&crate::model::variables::Row::Node(VariablePath::Watch(
        index,
        Vec::new(),
    )));
    // SAFETY: The item is one of the panel's row objects.
    let row = unsafe { panel.ui().inspector.outline.rowForItem(Some(&item)) };
    (row >= 0).then_some(row)
}

/// Types `expression` into the inspector's field and sends its action, as Return does.
pub fn type_watch(controller: &(impl AsWorkspace + ?Sized), expression: &str) {
    if let Some(panel) = of(controller) {
        let field = panel.ui().inspector.watch.clone();
        field.setStringValue(&ide_ui_common::util::ns(expression));
        // SAFETY: The field's action is the panel's `ideDebugAddWatch:`, which takes the field as its sender.
        unsafe { field.sendAction_to(field.action(), field.target().as_deref()) };
    }
}

/// Types `expression` into the newest console's field and sends its action, as Return does.
pub fn type_in_console(controller: &(impl AsWorkspace + ?Sized), expression: &str) {
    let Some(panel) = of(controller) else { return };
    let console = panel.ivars().links.borrow().consoles.last().cloned();
    if let Some(console) = console {
        let field = console.input_field();
        field.setStringValue(&ide_ui_common::util::ns(expression));
        // SAFETY: The field's action is the panel's `ideDebugEvaluate:`, which takes the field as its sender.
        unsafe { field.sendAction_to(field.action(), field.target().as_deref()) };
    }
}

/// Presses ↑ (`older`) or ↓ in the newest console's field, through the panel as the field's delegate; what the field
/// then holds.
pub fn console_arrow(controller: &(impl AsWorkspace + ?Sized), older: bool) -> Option<String> {
    let panel = of(controller)?;
    let console = panel.ivars().links.borrow().consoles.last().cloned()?;
    let field = console.input_field();
    let window = controller.as_workspace().window()?;
    // SAFETY: The window makes or returns its field editor for the field, which it holds.
    let editor = unsafe { window.fieldEditor_forObject(true, Some(&field)) }?;
    let editor = editor.downcast::<objc2_app_kit::NSTextView>().ok()?;
    let command = if older {
        objc2::sel!(moveUp:)
    } else {
        objc2::sel!(moveDown:)
    };
    let control: &objc2_app_kit::NSControl = &field;
    // SAFETY: The panel is the field's delegate and implements this method of NSControlTextEditingDelegate.
    let _: bool =
        unsafe { objc2::msg_send![&*panel, control: control, textView: &*editor, doCommandBySelector: command] };
    Some(field.stringValue().to_string())
}

/// A breakpoint's condition, hit count, log message and whether it is on.
pub(crate) type Settings = (Option<String>, Option<String>, Option<String>, bool);

pub fn breakpoint_at(controller: &(impl AsWorkspace + ?Sized), path: &Path, line: usize) -> Option<Settings> {
    let panel = of(controller)?;
    let model = panel.read();
    let b = model.breakpoints.at(path, line)?;
    Some((
        b.condition.clone(),
        b.hit_condition.clone(),
        b.log_message.clone(),
        b.enabled,
    ))
}

/// The titles of the context menu of row `row` of the panel's list or the inspector's, separators left out.
pub fn context_menu_titles(controller: &(impl AsWorkspace + ?Sized), inspector: bool, row: isize) -> Vec<String> {
    context_menu(controller, inspector, row).map_or_else(Vec::new, |menu| {
        menu.itemArray()
            .iter()
            .filter(|item| !item.isSeparatorItem())
            .map(|item| item.title().to_string())
            .collect()
    })
}

/// Chooses the entry `title` of the context menu of row `row`; whether the menu had it.
pub fn choose_in_context_menu(
    controller: &(impl AsWorkspace + ?Sized),
    inspector: bool,
    row: isize,
    title: &str,
) -> bool {
    let Some(menu) = context_menu(controller, inspector, row) else {
        return false;
    };
    let index = menu.indexOfItemWithTitle(&objc2_foundation::NSString::from_str(title));
    if index >= 0 {
        menu.performActionForItemAtIndex(index);
    }
    index >= 0
}

/// The context menu of row `row` of the panel's list or the inspector's, as a right click on the row opens it, filled
/// as AppKit has its delegate fill it before it shows.
fn context_menu(controller: &(impl AsWorkspace + ?Sized), inspector: bool, row: isize) -> Option<Retained<NSMenu>> {
    let panel = of(controller)?;
    let ui = panel.ui();
    let view = if inspector { &ui.inspector.outline } else { &ui.outline }.clone();
    let event = right_click(&view, row)?;
    let menu = view.menuForEvent(&event)?;
    let delegate = menu.delegate()?;
    // SAFETY: The panel is the menu's delegate and implements `menuNeedsUpdate:` of NSMenuDelegate.
    unsafe { objc2::msg_send![&*delegate, menuNeedsUpdate: &*menu] }
    Some(menu)
}

/// A right click on the middle of row `row` of `view`.
fn right_click(view: &NSOutlineView, row: isize) -> Option<Retained<objc2_app_kit::NSEvent>> {
    let window = view.window()?;
    let rect = view.rectOfRow(row);
    let middle = objc2_foundation::NSPoint::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    );
    let point = view.convertPoint_toView(middle, None);
    objc2_app_kit::NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
        objc2_app_kit::NSEventType::RightMouseDown,
        point,
        objc2_app_kit::NSEventModifierFlags::empty(),
        0.0,
        window.windowNumber(),
        None,
        0,
        1,
        1.0,
    )
}

/// A double click on row `row` of the panel's list: the list notes the clicked row and sends its double action.
pub fn double_click(controller: &(impl AsWorkspace + ?Sized), row: isize) {
    let Some(panel) = of(controller) else { return };
    let outline = panel.ui().outline.clone();
    if right_click(&outline, row)
        .and_then(|event| outline.menuForEvent(&event))
        .is_none()
    {
        return;
    }
    // SAFETY: The double action is the panel's `ideDebugDoubleClicked:`, which takes any sender.
    unsafe { outline.sendAction_to(outline.doubleAction(), outline.target().as_deref()) };
}

/// The inspector's row of the innermost scope's variable at `names` below the scope, such as `["point", "x"]`.
pub fn variable_row(controller: &(impl AsWorkspace + ?Sized), names: &[&str]) -> Option<isize> {
    let panel = of(controller)?;
    let scope = panel
        .read()
        .variables
        .scopes
        .as_ref()
        .and_then(|s| s.first().map(|s| s.name.clone()))?;
    let path = std::iter::once(scope)
        .chain(names.iter().map(|name| (*name).to_string()))
        .collect();
    let item = panel.inspector_item(&crate::model::variables::Row::Node(VariablePath::Scope(path)));
    // SAFETY: The item is one of the panel's row objects.
    let row = unsafe { panel.ui().inspector.outline.rowForItem(Some(&item)) };
    (row >= 0).then_some(row)
}

/// A double click on row `row` of the inspector: the list notes the clicked row and sends its double action, which
/// asks for the row's new value; whether the list took the click.
pub fn edit_value(controller: &(impl AsWorkspace + ?Sized), row: isize) -> bool {
    let Some(panel) = of(controller) else { return false };
    let outline = panel.ui().inspector.outline.clone();
    if right_click(&outline, row)
        .and_then(|event| outline.menuForEvent(&event))
        .is_none()
    {
        return false;
    }
    // SAFETY: The double action is the panel's `ideDebugEditValue:`, which takes any sender.
    unsafe { outline.sendAction_to(outline.doubleAction(), outline.target().as_deref()) };
    true
}

/// Types `text` into the newest console's field with the keyboard in it and presses Tab, through the panel as the
/// field's delegate; whether the panel took the key.
pub fn complete_in_console(controller: &(impl AsWorkspace + ?Sized), text: &str) -> Result<(), &'static str> {
    let panel = of(controller).ok_or("no debug panel")?;
    let console = panel
        .ivars()
        .links
        .borrow()
        .consoles
        .last()
        .cloned()
        .ok_or("no console")?;
    let window = controller.as_workspace().window().ok_or("no window")?;
    let field = console.input_field();
    field.setStringValue(&ide_ui_common::util::ns(text));
    window.makeFirstResponder(Some(&field));
    // A window in the background gives its field no editor, so the test takes the window's own and puts the caret
    // after the text.
    let editor = field
        .currentEditor()
        // SAFETY: The field belongs to this window, which hands out its own field editor for it.
        .or_else(|| unsafe { window.fieldEditor_forObject(true, Some(&field)) })
        .and_then(|editor| editor.downcast::<objc2_app_kit::NSTextView>().ok())
        .ok_or("no field editor")?;
    if editor.string().to_string() != text {
        editor.setString(&ide_ui_common::util::ns(text));
    }
    editor.setSelectedRange(objc2_foundation::NSRange::new(text.encode_utf16().count(), 0));
    let control: &objc2_app_kit::NSControl = &field;
    let command = objc2::sel!(insertTab:);
    // SAFETY: The panel is the field's delegate and implements this method of NSControlTextEditingDelegate.
    let took: bool =
        unsafe { objc2::msg_send![&*panel, control: control, textView: &*editor, doCommandBySelector: command] };
    if !took {
        let session = console.session.get();
        return Err(match session {
            None => "the console has no session",
            Some(id) if panel.session(id).is_none() => "the console's session is gone",
            Some(id) if !panel.read().completes(id) => "the session does not complete",
            Some(_) => "the field is not the console's",
        });
    }
    Ok(())
}

/// What the newest console's field holds.
pub fn console_field(controller: &(impl AsWorkspace + ?Sized)) -> Option<String> {
    let panel = of(controller)?;
    let console = panel.ivars().links.borrow().consoles.last().cloned()?;
    Some(console.input_field().stringValue().to_string())
}

/// Steps the rotor "Haltepunkte" of `editor` from the line at UTF-16 offset `from`, or from the start, forwards or
/// back, as VoiceOver does: what it reads there and where it lands.
pub fn rotor_step(editor: &NSView, from: Option<usize>, forward: bool) -> Option<(String, usize)> {
    use objc2_app_kit::{
        NSAccessibilityCustomRotor, NSAccessibilityCustomRotorItemResult, NSAccessibilityCustomRotorItemSearchDelegate,
        NSAccessibilityCustomRotorSearchDirection, NSAccessibilityCustomRotorSearchParameters,
    };
    // SAFETY: As in `rotors`, the getter takes no arguments and may answer nil.
    let rotors: Option<Retained<objc2_foundation::NSArray<NSAccessibilityCustomRotor>>> =
        unsafe { objc2::msg_send![editor, accessibilityCustomRotors] };
    let rotor = rotors?
        .to_vec()
        .into_iter()
        .find(|r| r.label().to_string() == splat_i18n::t("Haltepunkte"))?;
    let delegate = rotor.itemSearchDelegate()?;
    let parameters = NSAccessibilityCustomRotorSearchParameters::new();
    parameters.setSearchDirection(if forward {
        NSAccessibilityCustomRotorSearchDirection::Next
    } else {
        NSAccessibilityCustomRotorSearchDirection::Previous
    });
    if let Some(from) = from {
        let element: &NSView = editor;
        let current = NSAccessibilityCustomRotorItemResult::initWithTargetElement(
            NSAccessibilityCustomRotorItemResult::alloc(),
            objc2::runtime::ProtocolObject::from_ref(element),
        );
        current.setTargetRange(objc2_foundation::NSRange::new(from, 0));
        parameters.setCurrentItem(Some(&current));
    }
    let found = delegate.rotor_resultForSearchParameters(&rotor, &parameters)?;
    Some((found.customLabel()?.to_string(), found.targetRange().location))
}

/// Clicks the control of `command` in the panel's title row; whether it was enabled.
pub fn click_control(controller: &(impl AsWorkspace + ?Sized), command: Command) -> bool {
    let Some(panel) = of(controller) else { return false };
    let index = Command::CONTROLS.iter().position(|c| *c == command);
    let Some(button) = index.and_then(|i| panel.ui().controls.get(i).cloned()) else {
        return false;
    };
    let enabled = button.isEnabled();
    // SAFETY: A click without a sender, as the button sends its own action.
    unsafe { button.performClick(None) };
    enabled
}

/// Selects row `row` of the panel's list and puts the keyboard focus there, for the keys pressed next.
pub fn focus_list(controller: &(impl AsWorkspace + ?Sized), row: isize) -> bool {
    let Some(panel) = of(controller) else { return false };
    let outline = panel.ui().outline.clone();
    select_row(controller, row);
    controller
        .as_workspace()
        .window()
        .is_some_and(|window| window.makeFirstResponder(Some(&outline)))
}

/// Whether the panel says that nothing starts in an untrusted folder, and whether its start button is enabled.
pub fn trust_state(controller: &(impl AsWorkspace + ?Sized)) -> Option<(bool, bool)> {
    let panel = of(controller)?;
    let ui = panel.ui();
    Some((!ui.untrusted.isHidden(), ui.start.isEnabled()))
}

/// Clicks the button beside the panel's note about trust; whether there is one.
pub fn press_trust(controller: &(impl AsWorkspace + ?Sized)) -> bool {
    let Some(panel) = of(controller) else { return false };
    let button = panel
        .ui()
        .untrusted
        .arrangedSubviews()
        .iter()
        .find_map(|view| view.downcast::<objc2_app_kit::NSButton>().ok());
    match button {
        Some(button) => {
            // SAFETY: A click without a sender, as the button sends its own action.
            unsafe { button.performClick(None) };
            true
        }
        None => false,
    }
}
