//! What the user does in an agent tab: send, queue, attach, answer requests, pick model and mode.

use ide_ui_common::workspace_host::Files;
use std::sync::Arc;

use ide_session::RemoteControl;
use ide_thread::{Entry, EntryKind, Status, ToolView, UserMessage};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSMenu, NSPasteboard, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSPoint, NSURL};
use splat_i18n::{t, tf};

use super::acp::Agent;
use super::model::find_entry;
use super::tab::AgentTab;
use super::{format, style, ui};
use crate::work::Part;
use ide_ui_common::util::ns;

/// Whether `agent` gives prompts no id of its own, as ACP agents do, so the app's own id names a prompt.
pub(super) fn app_ids(agent: &Agent) -> bool {
    agent.is_acp() || agent.is_own()
}

pub(super) fn pop_up(menu: &NSMenu, view: &NSView) {
    let below = NSPoint::new(0.0, view.frame().size.height + 4.0);
    menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(view));
}

impl AgentTab {
    pub(super) fn entry(&self, id: u64) -> Option<Arc<Entry>> {
        find_entry(self.state.borrow().thread(), id)
    }

    /// The send button: sends, or stops the turn when there is nothing to send.
    pub fn send_or_stop(&self) {
        if self.can_send(&self.composer.text()) {
            self.submit();
        } else if self.status() != Status::Idle
            && !super::stop::too_soon_after_send(self.state.borrow().sent_at(), std::time::Instant::now())
        {
            self.stop_turn(super::Stop::Button);
        }
    }

    /// Sends the first queued message once the session rests.
    pub(super) fn send_queued(&self) {
        let Some(next) = self.state.borrow_mut().next_queued() else {
            return;
        };
        self.refresh_queue();
        self.send_message(next);
    }

    /// Sends `message`: to the tab's own session in the registry, else as the source takes it.
    pub(super) fn send_message(&self, message: UserMessage) {
        let own = self.state.borrow().source().tab_session().cloned();
        match own {
            Some(driven) => self.hand_over(&driven, message),
            None => self.deliver(message),
        }
    }

    pub(super) fn deliver(&self, mut message: UserMessage) {
        let app_ids = app_ids(&self.agent);
        if app_ids && message.message_id.is_none() {
            message.message_id = Some(format!("app-{}", ide_thread::ThreadId::new()));
        }
        let own_id = message.message_id.clone().filter(|_| app_ids);
        self.state.borrow_mut().delivering(&message);
        let text = message.text.clone();
        let sent = self.state.borrow().source().send(message);
        self.delivered(&text, sent.map(|uuid| uuid.or(own_id)), None);
    }

    /// Hands `message` to the tab's own session in the registry, which takes the checkpoint before it where the app
    /// takes them and tells with `Signal::Delivered` that it went out.
    fn hand_over(&self, driven: &crate::driven::Driven, mut message: UserMessage) {
        if app_ids(&self.agent) && message.message_id.is_none() {
            message.message_id = Some(format!("app-{}", ide_thread::ThreadId::new()));
        }
        self.state.borrow_mut().begin_send();
        self.refresh_composer();
        let prompt = ide_session::Prompt {
            message: message.clone(),
            #[cfg(feature = "checkpoints")]
            buffers: crate::host::host().unsaved_buffers(&self.cwd),
            ..ide_session::Prompt::default()
        };
        match driven.prompt(prompt) {
            Ok(turn) => self.state.borrow_mut().handed_over(turn, message),
            Err(error) => {
                self.launcher.not_sent(self, &message);
                self.state.borrow_mut().delivering(&message);
                self.delivered(&message.text, Err(error), None);
            }
        }
    }

    /// Takes in that a message of `text` went out, or did not.
    pub(super) fn delivered(
        &self,
        text: &str,
        sent: Result<Option<String>, ide_core::explain::Explained>,
        checkpoint: Option<crate::checkpoint::Checkpoint>,
    ) {
        match sent {
            Ok(id) => {
                self.state.borrow_mut().sent(id, checkpoint);
                #[cfg(feature = "checkpoints")]
                crate::checkpoint::review::turn_started(self);
            }
            Err(error) => {
                ide_core::diag::report("sending to the agent", &error);
                if self.composer.text().is_empty() {
                    self.composer.set_text(text);
                }
            }
        }
        self.refresh_composer();
    }

    /// The pills, the send button, the queue and the warning, as the state is.
    pub(super) fn refresh_composer(&self) {
        #[cfg(feature = "own-agent")]
        if self.agent.is_own() {
            return crate::own::refresh_own_composer(self);
        }
        if let Some(agent) = self.agent.acp_agent() {
            crate::acp::refresh_acp_pills(self, &agent);
            let state = self.state.borrow();
            self.composer.set_placeholder(state.placeholder());
            drop(state);
            return self.refresh_send(&self.composer.text());
        }
        let state = self.state.borrow();
        self.composer.model.setTitle(&ns(&state.model_pill()));
        let (mode_title, mode_symbol) = state.mode_pill();
        self.composer.mode.setTitle(&ns(&mode_title));
        self.composer
            .mode
            .setImage(ide_ui_common::util::symbol(mode_symbol, &mode_title).as_deref());
        self.composer
            .mode
            .setImagePosition(objc2_app_kit::NSCellImagePosition::ImageLeading);
        let locked = state.source().driven().is_some();
        self.composer.mode.setEnabled(!locked);
        self.composer.sandbox.setEnabled(!locked);
        let look = state.sandbox_look();
        let tint = if look.on {
            objc2_app_kit::NSColor::systemGreenColor()
        } else {
            objc2_app_kit::NSColor::secondaryLabelColor()
        };
        self.composer
            .sandbox
            .setImage(ide_ui_common::util::symbol(look.symbol, look.tip).as_deref());
        self.composer.sandbox.setContentTintColor(Some(&tint));
        self.composer.sandbox.setToolTip(Some(&ns(look.tip)));
        if locked {
            let tip = t("Der Auftrag legt Modus und Sandbox fest");
            self.composer.mode.setToolTip(Some(&ns(tip)));
            self.composer.sandbox.setToolTip(Some(&ns(tip)));
        }
        self.composer.set_placeholder(state.placeholder());
        drop(state);
        self.refresh_send(&self.composer.text());
    }

    /// The send button for `text` in the composer.
    pub(super) fn refresh_send(&self, text: &str) {
        let can_send = self.can_send(text);
        self.composer.show_running(self.state.borrow().running(), can_send);
    }

    /// Whether there is something to send with `text` in the composer.
    fn can_send(&self, text: &str) -> bool {
        !text.trim().is_empty() || self.composer.field.has_attachments()
    }

    /// The queued messages above the composer, each with a button that drops it.
    pub(super) fn refresh_queue(&self) {
        for view in self.queue_view.arrangedSubviews().iter() {
            self.queue_view.removeArrangedSubview(&view);
            view.removeFromSuperview();
        }
        let queue: Vec<(usize, String)> = (self.state.borrow().queue().iter().enumerate())
            .filter(|(_, m)| m.waiting_key().is_none())
            .map(|(n, m)| (n, m.text.clone()))
            .collect();
        // Derived from the session's activity rather than kept as an entry, so no missed end leaves it standing (E286).
        let compacting = self.state.borrow().compacting();
        if compacting {
            let spinner = ui::spinner(self.mtm);
            let label = ui::label(
                self.mtm,
                t("Verdichtet den Kontext …"),
                &style::chat_small(),
                &objc2_app_kit::NSColor::secondaryLabelColor(),
            );
            let spacer = ui::spacer(self.mtm);
            ui::add_full_width(&self.queue_view, &ui::row(self.mtm, 6.0, &[&spinner, &label, &spacer]));
        }
        for (n, text) in &queue {
            let mtm = self.mtm;
            let icon = ui::icon(
                mtm,
                "clock",
                t("Wartet"),
                style::chat(11.0),
                &objc2_app_kit::NSColor::secondaryLabelColor(),
            );
            let label = ui::label(
                mtm,
                &tf("Wartet: {}", &[&format::first_line(text, 120)]),
                &style::chat_small(),
                &objc2_app_kit::NSColor::secondaryLabelColor(),
            );
            let remove = ui::symbol_button(
                mtm,
                "xmark.circle.fill",
                t("Aus der Warteschlange nehmen"),
                style::chat(11.0),
                &self.target,
                sel!(ideAgentRemoveQueued:),
                isize::try_from(*n).unwrap_or(-1),
            );
            let spacer = ui::spacer(mtm);
            let row = ui::row(mtm, 6.0, &[&icon, &label, &spacer, &remove]);
            ui::add_full_width(&self.queue_view, &row);
        }
        self.queue_view.setHidden(queue.is_empty() && !compacting);
    }

    /// Drops the message at `index` from the messages waiting for the running turn to end.
    pub fn remove_queued(&self, index: usize) {
        self.state.borrow_mut().remove_queued(index);
        self.refresh_queue();
    }

    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    pub fn take_pasteboard(&self, pasteboard: &NSPasteboard) -> bool {
        self.composer.field.take_pasteboard(pasteboard)
    }

    /// `+`: files and pictures from an open panel.
    pub(crate) fn attach(&self) {
        self.composer.field.attach();
    }

    /// The sandbox switch: the CLI takes it at start, so a resting session starts again with it.
    pub fn toggle_sandbox(&self) {
        #[cfg(feature = "own-agent")]
        if self.agent.is_own() {
            return crate::own::own_toggle_sandbox(self);
        }
        if self.agent.acp_agent().is_some_and(|a| !a.sandbox_available()) {
            return;
        }
        let restart = {
            let mut state = self.state.borrow_mut();
            state.toggle_sandbox();
            state.source().is_live() && state.status() == Status::Idle
        };
        self.refresh_composer();
        if restart {
            let source = self.state.borrow_mut().end();
            source.end();
            self.launcher.start(self);
        }
    }

    /// Bookmarks the session in the agents panel, or takes its bookmark away.
    pub fn toggle_bookmark(&self) {
        let on = self.state.borrow_mut().toggle_bookmark();
        let Some(state) = self.agents() else { return };
        crate::agent_panel::set_bookmarked(&state, &self.thread_id, on);
        self.refresh_in(&state);
        if let Some(controller) = self.controller() {
            super::changed(&state, &controller);
        }
    }

    /// Opens a new session of the agent in another tab and moves the keyboard focus to its composer.
    pub fn new_session(&self) {
        if let Some(controller) = self.controller()
            && let Some(tab) = super::open_agent(&controller, self.agent.clone(), None)
        {
            tab.focus_composer();
        }
    }

    /// Renames the session, as the title's double click and the session list do.
    pub fn rename(&self) {
        let Some(name) = ask_text(self.mtm, t("Sitzung umbenennen"), &self.title()) else {
            return;
        };
        self.set_title(&name);
    }

    /// Names the session `name` in the tab and in the index.
    pub(crate) fn set_title(&self, name: &str) {
        self.state.borrow_mut().set_custom_title(name.to_string());
        crate::agent_panel::rename(&self.thread_id, name);
        self.persist();
        let Some(state) = self.agents() else { return };
        self.refresh_in(&state);
        if let Some(controller) = self.controller() {
            super::changed(&state, &controller);
        }
    }

    /// Trusts the tab's workspace; its agent tabs then start their sessions again with the project's configuration
    /// (E22).
    pub(crate) fn trust_workspace(&self) {
        crate::host::host().trust(self.controller.id(), &self.cwd);
    }

    /// Asks whether the remote workspace may run programs on its server, where the agent then starts.
    pub(crate) fn ask_run_there(&self) {
        crate::host::host().ask_run_there(&self.cwd);
    }

    /// Starts the session again after it could not start or ended.
    pub fn retry(&self) {
        self.launcher.start(self);
    }

    /// Signs an ACP agent in with its method `index`; for Claude, opens a terminal in the folder, where `claude` signs
    /// in by itself.
    pub fn sign_in(&self, index: usize) {
        if self.agent.is_acp() {
            return self.launcher.acp_sign_in(self, index);
        }
        if let Some(controller) = self.controller() {
            crate::host::host().open_terminal(controller.id(), &self.cwd);
        }
    }

    /// Opens the activity view of `part` of the session below `anchor`, else below the head's button for it.
    pub fn show_work(&self, part: Part, anchor: Option<&NSView>) {
        let fallback = ui::view(self.header.work_button(part));
        if let Some(tabs) = self.agents() {
            crate::activity::show(&tabs, self.key, part, anchor.unwrap_or(&fallback));
        }
    }

    /// Whether the list of `part` has anything to show, as its button in the head says.
    pub fn has_work(&self, part: Part) -> bool {
        crate::work::tally(&self.view_snapshot(), part).listed > 0
    }

    /// Brings the head's buttons for the session's subagents and background processes up to date.
    pub(super) fn refresh_work(&self) {
        let thread = self.view_snapshot();
        let reports = matches!(self.agent, Agent::Claude) || self.state.borrow().source().is_codex();
        for part in [Part::Subagents, Part::Background] {
            let tally = crate::work::tally(&thread, part);
            let silent = (!reports && tally.listed == 0).then(|| self.agent.name());
            self.header.set_work(part, tally, silent);
        }
        crate::activity::changed(self.key);
    }

    /// Shows only the conversation, without tools, thinking and status lines, or everything again.
    pub fn toggle_focus_view(&self) {
        let on = !self.timeline().focus_view();
        self.timeline().set_focus_view(on);
        self.header.set_focus_view(on);
    }

    /// The phone in the head: connects the session to Remote Control, or offers its page and its end.
    pub fn remote_control(&self, view: &NSView) {
        if let Some(session) = self.codex_remote.session(self) {
            self.codex_remote.click(self, &session, view);
            return;
        }
        let Some(session) = self.session() else { return };
        match session.remote_control() {
            RemoteControl::Off | RemoteControl::Failed(_) | RemoteControl::Taken(_) => {
                self.menus.set_remote_control(self, &session, true);
            }
            RemoteControl::Connected(_) => pop_up(&self.menus.remote_items(self), view),
            RemoteControl::Connecting | RemoteControl::Unavailable => {}
        }
    }

    /// Copies the answer `id` as markdown.
    pub(crate) fn copy_entry(&self, id: u64) {
        let Some(entry) = self.entry(id) else { return };
        let EntryKind::AgentMessage(message) = &entry.kind else {
            return;
        };
        copy_text(&message.markdown);
    }

    /// Opens the file a Read, Edit or Write card names.
    pub(crate) fn open_path_of(&self, id: u64) {
        let Some(entry) = self.entry(id) else { return };
        let EntryKind::ToolCall(call) = &entry.kind else { return };
        let path = match &call.view {
            ToolView::Read { path, .. } | ToolView::Edit { path, .. } | ToolView::Write { path, .. } => path.clone(),
            _ => return,
        };
        let path = self.cwd.join(path);
        if let Some(controller) = self.controller() {
            controller.open_file(&path);
        }
    }

    /// Opens the file or folder a clicked link of an answer names; `false` for an address AppKit opens.
    pub(crate) fn open_link(&self, address: &str) -> bool {
        match super::links::click(address, &self.cwd) {
            super::links::Click::AppKit => return false,
            // A folder's bundle would start as an app, so it is only shown.
            super::links::Click::Path(path) if path.is_dir() => {
                let url = NSURL::fileURLWithPath(&ns(&path.to_string_lossy()));
                NSWorkspace::sharedWorkspace().activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
            }
            super::links::Click::Path(path) => match self.controller() {
                Some(controller) => controller.open_file(&path),
                None => objc2_app_kit::NSBeep(),
            },
            super::links::Click::Nothing => objc2_app_kit::NSBeep(),
        }
        true
    }
}

pub(super) const REMOTE_OPEN: isize = 0;
pub(super) const REMOTE_COPY: isize = 1;
pub(super) const REMOTE_END: isize = 2;

pub(super) fn copy_text(text: &str) {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    pasteboard.setString_forType(
        &ns(text),
        ide_ui_common::constant!(objc2_app_kit::NSPasteboardTypeString),
    );
}

/// The tag of a menu item that stands for the `n`th thing offered.
pub(super) fn index_tag(n: usize) -> isize {
    isize::try_from(n).unwrap_or(-1)
}

/// Asks for a line of text; `None` when the user cancels or leaves it empty.
pub(crate) fn ask_text(mtm: MainThreadMarker, title: &str, current: &str) -> Option<String> {
    let field = objc2_app_kit::NSTextField::textFieldWithString(&ns(current), mtm);
    field.setFrame(objc2_foundation::NSRect::new(
        NSPoint::new(0.0, 0.0),
        objc2_foundation::NSSize::new(300.0, 24.0),
    ));
    let answer = Alert::new(mtm, title)
        .button(t("OK"), Role::Plain)
        .button(t("Abbrechen"), Role::Plain)
        .accessory(&field)
        .focus(&field)
        .run_modal();
    if !first(answer) {
        return None;
    }
    let text = field.stringValue().to_string().trim().to_string();
    (!text.is_empty()).then_some(text)
}
