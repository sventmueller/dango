//! What the user does in an agent tab: send or stop, attach, name, sign in, and what the composer and the head show of it.

use std::sync::Arc;

use ide_session::RemoteControl;
use ide_thread::{Entry, Status};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::MainThreadMarker;
use objc2_app_kit::{NSColor, NSMenu, NSPasteboard, NSView};
use objc2_foundation::NSPoint;
use splat_i18n::t;

use super::acp::Agent;
use super::composer::{ModePill, ModelPill, Pills, SandboxPill};
use super::model::{State, find_entry};
use super::tab::AgentTab;
use super::ui;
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

/// The composer's pills of a tab of `agent` in `state`.
fn pills(agent: &Agent, state: &State) -> Pills {
    #[cfg(feature = "own-agent")]
    if agent.is_own() {
        return crate::own::pills(state);
    }
    match agent.acp_agent() {
        Some(agent) => crate::acp::pills(state, &agent),
        None => claude_pills(state),
    }
}

/// The pills of a Claude tab; a work order's session keeps the mode and the sandbox the order set.
fn claude_pills(state: &State) -> Pills {
    let locked = state.source().driven().is_some();
    let kept = || t("Der Auftrag legt Modus und Sandbox fest").to_string();
    let (title, symbol) = state.mode_pill();
    let waiting = || t("Der Agent hat den Wechsel noch nicht bestätigt").to_string();
    let look = state.sandbox_look();
    Pills {
        model: ModelPill {
            title: state.model_pill(),
            enabled: true,
        },
        mode: ModePill {
            title,
            symbol,
            symbol_leads: true,
            enabled: !locked,
            tip: if locked {
                Some(kept())
            } else {
                state.mode_waiting().then(waiting)
            },
        },
        sandbox: SandboxPill {
            symbol: look.symbol(),
            tint: if look.on() {
                NSColor::systemGreenColor()
            } else {
                NSColor::secondaryLabelColor()
            },
            says: look.tip().to_string(),
            enabled: !locked,
            tip: if locked { kept() } else { look.tip().to_string() },
        },
    }
}

impl AgentTab {
    pub(super) fn entry(&self, id: u64) -> Option<Arc<Entry>> {
        find_entry(self.state.borrow().thread(), id)
    }

    /// The send button: sends, or stops the turn when there is nothing to send.
    pub fn send_or_stop(&self) {
        if self.send_dictation() {
            return;
        }
        if self.can_send(&self.views.composer().text()) {
            self.submit();
        } else if self.state.borrow().busy()
            && !super::stop::too_soon_after_send(self.state.borrow().sent_at(), std::time::Instant::now())
        {
            self.stop_turn(super::Stop::Button);
        }
    }

    /// The pills and the send button, as the state is.
    pub(super) fn refresh_composer(&self) {
        self.outbox.save(self);
        let (pills, placeholder) = {
            let state = self.state.borrow();
            (pills(self.identity.agent(), &state), state.placeholder())
        };
        self.views.composer().show_pills(&pills);
        self.views.composer().set_placeholder(placeholder);
        self.refresh_send(&self.views.composer().text());
    }

    /// The send button for `text` in the composer.
    pub(super) fn refresh_send(&self, text: &str) {
        let can_send = self.can_send(text);
        self.views
            .composer()
            .show_running(self.state.borrow().running(), can_send);
    }

    /// Whether there is something to send with `text` in the composer.
    fn can_send(&self, text: &str) -> bool {
        !text.trim().is_empty()
            || self.views.composer().field.has_attachments()
            || crate::host::host().is_dictating(&self.views.composer().field.text_view)
    }

    /// The queued messages above the composer, each with a button that drops it.
    pub(super) fn refresh_queue(&self) {
        self.outbox.save(self);
        let (compacting, queue) = {
            let state = self.state.borrow();
            // Derived from the session's activity rather than kept as an entry, so no missed end leaves it standing.
            (state.compacting(), crate::tab::listed(state.queue()))
        };
        self.views.show_queue(compacting, &queue);
    }

    /// Drops the message at `index` from the messages waiting for the running turn to end.
    pub fn remove_queued(&self, index: usize) {
        self.state.borrow_mut().remove_queued(index);
        self.refresh_queue();
    }

    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    pub fn take_pasteboard(&self, pasteboard: &NSPasteboard) -> bool {
        self.views.composer().field.take_pasteboard(pasteboard)
    }

    /// `+`: files and pictures from an open panel.
    pub(crate) fn attach(&self) {
        self.views.composer().field.attach();
    }

    /// The sandbox switch: the CLI takes it at start, so a resting session starts again with it.
    pub fn toggle_sandbox(&self) {
        #[cfg(feature = "own-agent")]
        if self.identity.agent().is_own() {
            return crate::own::own_toggle_sandbox(self);
        }
        if self
            .identity
            .agent()
            .acp_agent()
            .is_some_and(|a| !a.sandbox_available())
        {
            return;
        }
        crate::leave::to_end(self, |tab| {
            let restart = {
                let mut state = tab.state.borrow_mut();
                state.toggle_sandbox();
                state.source().is_live() && state.status() == Status::Idle
            };
            tab.refresh_composer();
            if restart {
                let source = tab.state.borrow_mut().end();
                source.end();
                tab.launcher.start(tab);
            }
        });
    }

    /// Bookmarks the session in the agents panel, or takes its bookmark away.
    pub fn toggle_bookmark(&self) {
        let on = self.state.borrow_mut().toggle_bookmark();
        let Some(state) = self.agents() else { return };
        crate::agent_panel::set_bookmarked(&state, self.thread_id(), on);
        self.refresh_in(&state);
        if let Some(controller) = self.controller() {
            super::changed(&state, &controller);
        }
    }

    /// Opens a new session of the agent in another tab and moves the keyboard focus to its composer.
    pub fn new_session(&self) {
        if let Some(controller) = self.controller()
            && let Some(tab) = super::open_agent(&controller, self.identity.agent().clone(), None)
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
    pub fn set_title(&self, name: &str) {
        self.state.borrow_mut().set_custom_title(name.to_string());
        crate::agent_panel::rename(self.thread_id(), name);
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
        crate::host::host().trust(self.place.workspace().id(), self.cwd());
    }

    /// Asks whether the remote workspace may run programs on its server, where the agent then starts.
    pub(crate) fn ask_run_there(&self) {
        crate::host::host().ask_run_there(self.cwd());
    }

    /// Starts the session again after it could not start or ended.
    pub fn retry(&self) {
        self.launcher.start(self);
    }

    /// Signs an ACP agent in with its method `index`; for Claude, opens a terminal in the folder, where `claude` signs
    /// in by itself.
    pub fn sign_in(&self, index: usize) {
        if self.identity.agent().is_acp() {
            return self.launcher.acp_sign_in(self, index);
        }
        if let Some(controller) = self.controller() {
            crate::host::host().open_terminal(controller.id(), self.cwd());
        }
    }

    /// Opens the activity view of `part` of the session below `anchor`, else below the head's button for it.
    pub fn show_work(&self, part: Part, anchor: Option<&NSView>) {
        let fallback = ui::view(self.views.header().work_button(part));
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
        let reports = matches!(self.identity.agent(), Agent::Claude) || self.state.borrow().source().reports_work();
        for part in [Part::Subagents, Part::Background] {
            let tally = crate::work::tally(&thread, part);
            let silent = (!reports && tally.listed == 0).then(|| self.identity.agent().name());
            self.views.header().set_work(part, tally, silent);
        }
        crate::activity::changed(self.key);
    }

    /// Shows only the conversation, without tools, thinking and status lines, or everything again.
    pub fn toggle_focus_view(&self) {
        let on = !self.conversation().focus_view();
        self.conversation().set_focus_view(on);
        self.views.header().set_focus_view(on);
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
