//! What the panel's controls, checkboxes, menus and fields do, and how the panel shows the model again afterwards.

use ide_ui_common::panel::TreeOwner;
use ide_ui_common::workspace_host::Notices;
use std::path::Path;

use objc2::DefinedClass;
use objc2::runtime::AnyObject;
use objc2_app_kit::{NSButton, NSControlStateValueOn, NSTextField};

use super::lists::RowKey;
use super::model::Command;
use super::model::breakpoints::Edit;
use super::model::rows::Key;
use super::model::variables::{Part, Row};
use super::panel::DebugPanel;
use ide_ui_common::build::place_of;

impl DebugPanel {
    /// Runs a control's or the Debug menu's command on the current session.
    pub(crate) fn run_command(&self, command: Command) {
        let effects = self.model().run(command);
        self.apply(effects);
    }

    /// Whether `command` can run now, for the controls and the Debug menu.
    pub(crate) fn can(&self, command: Command) -> bool {
        self.read().can(command)
    }

    /// Sets or clears the breakpoint at `line` of `path`, as a click in the gutter and ⌘\ do.
    pub(crate) fn toggle_breakpoint(&self, path: &Path, line: usize) {
        let effects = {
            let mut model = self.model();
            model.breakpoints.toggle(path, line);
            model.breakpoints_changed(Some(path.to_path_buf()))
        };
        self.apply(effects);
    }

    pub(crate) fn change_breakpoint(&self, path: &Path, line: usize, edit: Edit) {
        let effects = {
            let mut model = self.model();
            if !model.breakpoints.change(path, line, edit) {
                return;
            }
            model.breakpoints_changed(Some(path.to_path_buf()))
        };
        self.apply(effects);
    }

    /// The edits of `path`'s text moved its breakpoints; sessions learn the new lines.
    pub fn text_changed(&self, path: &Path, change: &ide_document::Change) {
        let effects = {
            let mut model = self.model();
            if !model.breakpoints.shift(path, change) {
                return;
            }
            model.breakpoints_changed(Some(path.to_path_buf()))
        };
        self.apply(effects);
    }

    pub(super) fn breakpoint_switched(&self, sender: Option<&AnyObject>) {
        let Some(index) = place_of(sender) else { return };
        let on = sender
            .and_then(|s| s.downcast_ref::<NSButton>())
            .is_some_and(|b| b.state() == NSControlStateValueOn);
        let found = self
            .read()
            .breakpoints
            .all()
            .get(index)
            .map(|b| (b.path.clone(), b.line));
        if let Some((path, line)) = found {
            self.change_breakpoint(&path, line, Edit::Enable(on));
        }
    }

    pub(super) fn filter_switched(&self, sender: Option<&AnyObject>) {
        let Some(index) = place_of(sender) else { return };
        let on = sender
            .and_then(|s| s.downcast_ref::<NSButton>())
            .is_some_and(|b| b.state() == NSControlStateValueOn);
        let id = self.read().filters.get(index).map(|f| f.id.clone());
        if let Some(id) = id {
            let effects = self.model().set_filter(&id, on);
            self.apply(effects);
        }
    }

    pub(super) fn watch_typed(&self, sender: Option<&AnyObject>) {
        let Some(field) = sender.and_then(|s| s.downcast_ref::<NSTextField>()) else {
            return;
        };
        let text = field.stringValue().to_string();
        self.add_watch(&text);
        field.setStringValue(&ide_ui_common::util::ns(""));
    }

    /// Adds a watch expression, which the inspector shows and evaluates while the program is paused.
    pub(crate) fn add_watch(&self, expression: &str) {
        let effects = self.model().add_watch(expression);
        self.apply(effects);
    }

    pub(super) fn remove_watch_of(&self, sender: Option<&AnyObject>) {
        if let Some(index) = place_of(sender) {
            let effects = self.model().remove_watch(index);
            self.apply(effects);
        }
    }

    pub(super) fn edit_breakpoint_of(&self, sender: Option<&AnyObject>) {
        if let Some((what, path, line)) = super::gutter::menu_target(sender) {
            super::gutter::edit(self, what, &path, line);
        }
    }

    pub(super) fn remove_breakpoint_of(&self, sender: Option<&AnyObject>) {
        if let Some((_, path, line)) = super::gutter::menu_target(sender)
            && self.read().breakpoints.at(&path, line).is_some()
        {
            self.toggle_breakpoint(&path, line);
        }
    }

    /// Shows the model again: the list with its rows open as the model and the user want them, the controls, the
    /// inspector, the editors' breakpoints and paused line, and the activity view.
    pub(crate) fn refresh(&self) {
        self.show_model(true);
    }

    /// Shows the model again once the answers already on their way to the main thread are in, the panel's list only
    /// with `panel`; for what an adapter says, which comes in bursts.
    pub(crate) fn refresh_soon(&self, panel: bool) {
        if self.ivars().redraw.later(panel) {
            let handle = self.handle();
            ide_ui_common::util::main_soon(move || {
                handle.with(|panel| {
                    panel.ivars().redraw.turn_came();
                    panel.flush();
                });
            });
        }
    }

    /// Shows what [`refresh_soon`](Self::refresh_soon) holds back, now.
    pub(crate) fn flush(&self) {
        if let Some(panel) = self.ivars().redraw.due() {
            self.show_model(panel);
        }
    }

    fn show_model(&self, panel: bool) {
        self.ivars().redraw.shown();
        let ui = self.ui();
        let model = self.read();
        let detaches = super::model::stops_by_detaching(&model);
        ui.enable_controls(&|command| model.can(command), detaches);
        let trusted = crate::there::Place::of(self).allowed();
        ui.untrusted.setHidden(trusted);
        ui.start.setEnabled(
            trusted
                && !model
                    .sessions
                    .iter()
                    .any(|s| s.phase == super::model::session::Phase::Starting),
        );
        let open = model.open_rows();
        drop(model);
        let lists = self.lists();
        for list in lists.both() {
            list.tree().drop_hidden_cells();
        }
        if panel {
            let open: Vec<RowKey> = open.into_iter().map(RowKey::Panel).collect();
            lists.panel.reload(&ui.outline, &open);
        }
        let mut parts = vec![Row::Part(Part::Variables), Row::Part(Part::Watches)];
        // The innermost scope stands open, as its variables are what the user wants to see first.
        if let Some(first) = self.read().variables.children(None).into_iter().next() {
            parts.push(Row::Node(first));
        }
        let parts: Vec<RowKey> = parts.into_iter().map(RowKey::Inspector).collect();
        lists.inspector.reload(&ui.inspector.outline, &parts);
        for list in lists.both() {
            list.forget_gone(&self.read());
        }
        if let Some(window) = self.controller() {
            crate::host::host().refresh_editors(window.id());
        }
        if let Some(controller) = self.controller() {
            controller.refresh_activity();
        }
        self.ivars().agents.waiting.look(self);
    }

    /// Selects the row of the paused frame, as a stop does.
    pub(crate) fn select_paused_frame(&self) {
        let selection = self.read().selected;
        let Some(selection) = selection else { return };
        let Some(thread) = selection.thread else { return };
        let frame = Key::Frame(selection.session, thread, selection.frame);
        self.lists().panel.show(&self.ui().outline, RowKey::Panel(frame));
    }
}
