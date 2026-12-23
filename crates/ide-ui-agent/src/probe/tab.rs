//! What the self-test reads from and does with an agent tab.

use std::path::PathBuf;
use std::rc::Rc;

use ide_thread::{Thread, ThreadId};
use objc2::rc::Retained;
use objc2_app_kit::{NSStackView, NSView};

use super::TimelineProbe;
use crate::acp::Agent;
use crate::composer::Composer;
use crate::composer::selftest_probe::buttons;
use crate::tab::AgentTab;
use ide_ui_common::workspace_host::Workspace;

/// A menu of the composer or the head, as a click on its button shows it.
pub enum TabMenu {
    Slash,
    Model,
    Mode,
    /// The clock's menu of past sessions.
    History,
    /// The phone's menu while the session is connected to Remote Control.
    Remote,
}

/// What the self-test reads from a tab.
pub struct Inspection {
    pub rows: usize,
    pub built: usize,
    pub visible: Vec<String>,
    pub pills: Vec<String>,
    pub composer: bool,
    pub status: Vec<String>,
    pub title: String,
    pub subagents: Vec<String>,
    pub background: Vec<String>,
    /// The tooltip of the head's Remote Control button, while it shows.
    pub remote: Option<String>,
}

/// The self-test's hold on an agent tab: what it reads from the tab and does with it.
pub struct TabProbe<'a> {
    tab: &'a AgentTab,
}

impl<'a> TabProbe<'a> {
    pub(super) fn of(tab: &'a AgentTab) -> Self {
        Self { tab }
    }

    /// The tab the probe reads.
    pub(crate) fn tab(&self) -> &'a AgentTab {
        self.tab
    }

    pub(crate) fn composer(&self) -> &'a Composer {
        self.tab.views.composer()
    }
}

/// A tab that plays recordings, with no process behind it; `state` holds the agent tabs.
pub(crate) fn open_replay(controller: &Workspace, state: &Rc<crate::State>) -> Option<Rc<AgentTab>> {
    let cwd = controller.project_root().or_else(|| controller.project())?;
    Some(open_replay_in(controller, state, cwd))
}

/// A tab that plays recordings in `cwd`, for the self-test, in the app's session registry.
pub(crate) fn open_replay_in(controller: &Workspace, state: &Rc<crate::State>, cwd: PathBuf) -> Rc<AgentTab> {
    let thread = Thread::new(ThreadId::new(), ide_session::agents::CLAUDE, &cwd);
    let tab = AgentTab::shared(AgentTab::build(
        controller,
        state,
        Agent::Claude,
        cwd,
        thread.clone(),
        crate::source::Source::Idle,
    ));
    if let Some(source) = tab
        .launcher
        .sessions()
        .and_then(|sessions| ide_ui_agent_model::probe::replay(sessions, thread))
    {
        let replaced = tab.state.borrow_mut().started(source);
        replaced.end();
    }
    tab.add_to_window(state, controller);
    tab
}

impl TabProbe<'_> {
    /// Plays recorded lines.
    pub fn feed(&self, lines: &str) {
        let (changes, snapshot) = ide_ui_agent_model::probe::feed(&mut self.tab.state.borrow_mut(), lines);
        if let Some(snapshot) = snapshot {
            self.tab.absorb(snapshot, &changes);
        }
    }

    /// The tooltip of the head's button for `part`, whether it can be clicked and whether it shows the accent colour.
    pub fn work_button(&self, part: crate::work::Part) -> (String, bool, bool) {
        let button = self.tab.views.header().work_button(part);
        let tip = button.toolTip().map(|t| t.to_string()).unwrap_or_default();
        let accent = button
            .contentTintColor()
            .is_some_and(|c| c == objc2_app_kit::NSColor::controlAccentColor());
        (tip, button.isEnabled(), accent)
    }

    /// Shows `title` in the head for a moment and measures it as [`Header::title_widths`] does.
    pub fn title_widths(&self, title: &str) -> (f64, f64, f64) {
        self.tab.views.header().set_title(title);
        let widths = self.tab.views.header().title_widths();
        self.tab.refresh();
        widths
    }

    /// Answers the permission request of entry `id` as its button tagged `what` does.
    pub fn permission(&self, id: u64, what: u8) {
        let _ = self.tab.request(id).permission(what, None);
    }

    /// Whether the note about the untrusted workspace shows.
    pub fn trust_note_shown(&self) -> bool {
        self.tab.views.trust_note().is_shown()
    }

    /// What the self-test reads from the tab.
    pub fn inspect(&self) -> Inspection {
        let thread = self.tab.snapshot();
        let timeline = TimelineProbe::of(self.tab.conversation());
        Inspection {
            rows: timeline.count(),
            built: timeline.built(),
            visible: timeline.visible_summaries(),
            pills: buttons(self.composer())[..2]
                .iter()
                .map(|b| b.title().to_string())
                .collect(),
            composer: self.composer().card().window().is_some() && !self.composer().card().isHidden(),
            status: self.tab.views.status().texts(),
            title: self.tab.title(),
            subagents: thread.subagents().iter().map(|s| s.description.clone()).collect(),
            background: thread.background().iter().map(|b| b.label.clone()).collect(),
            remote: self.tab.views.header().remote_tip(),
        }
    }

    /// Keeps the thread off Remote Control whatever the user's Claude settings say, so a live self-test registers
    /// nothing on claude.ai.
    pub fn keep_remote_control_off(&self) {
        self.tab.state.borrow_mut().set_remote(false);
    }

    /// Picks the model for the next start.
    pub fn use_model(&self, model: &str) {
        self.tab.state.borrow_mut().pick_model(model.to_string());
    }

    /// Picks `model`, `effort` and `mode` as the pills' menus do, and has them confirmed as a session would, which the
    /// recording does not, so they are remembered for the agent's next sessions.
    pub fn pick_all(&self, model: &str, effort: &str, mode: &str) {
        {
            self.tab.menus.offer(
                vec![model.to_string()],
                vec![effort.to_string()],
                vec![mode.to_string()],
            );
        }
        self.tab.menus.pick_model(self.tab, 0);
        self.tab.menus.pick_effort(self.tab, 0);
        self.tab.menus.pick_mode(self.tab, 0);
        ide_ui_agent_model::probe::confirm_asked(&mut self.tab.state.borrow_mut());
        crate::menus::keep_confirmed(self.tab);
    }

    /// Picks the mode `mode` as the mode pill's menu does, which remembers it for the agent's next sessions.
    pub fn pick_mode_id(&self, mode: &str) {
        self.tab.menus.offer(Vec::new(), Vec::new(), vec![mode.to_string()]);
        self.tab.menus.pick_mode(self.tab, 0);
    }

    /// The model, effort and mode the session runs with or starts with.
    pub fn picks(&self) -> (Option<String>, Option<String>, String) {
        let state = self.tab.state.borrow();
        let picks = state.picks();
        (
            picks.model().map(str::to_string),
            picks.effort().map(str::to_string),
            picks.mode().to_string(),
        )
    }

    /// Switches to the permission mode `mode`, as the mode pill's menu does.
    pub fn use_mode(&self, mode: &str) {
        self.tab.state.borrow().source().set_mode(mode, |_| ());
        self.tab.state.borrow_mut().pick_mode(mode.to_string());
        self.tab.refresh_composer();
    }

    /// The views that show at the foot of the tab besides the composer and its status line, with their heights.
    pub fn foot_extras(&self) -> Option<Vec<(String, f64)>> {
        // SAFETY: Asking for the superview only reads; the foot holds the composer while the tab lives.
        let foot = unsafe { self.composer().card().superview() }.and_then(|v| v.downcast::<NSStackView>().ok())?;
        foot.layoutSubtreeIfNeeded();
        let own: [&NSView; 2] = [self.composer().card(), &self.tab.views.status().view];
        Some(
            foot.arrangedSubviews()
                .iter()
                .filter(|view| !view.isHidden() && !own.iter().any(|o| std::ptr::eq(*o, &**view)))
                .map(|view| {
                    (
                        view.class().name().to_string_lossy().into_owned(),
                        view.frame().size.height,
                    )
                })
                .collect(),
        )
    }

    /// Whether the mode pill and the sandbox pill take clicks.
    pub fn mode_and_sandbox_enabled(&self) -> (bool, bool) {
        let [_, mode, sandbox, _] = buttons(self.composer());
        (mode.isEnabled(), sandbox.isEnabled())
    }

    /// Types `text` into the composer and sends it, as Return would.
    pub fn type_and_send(&self, text: &str) {
        self.composer().set_text(text);
        self.tab.refresh_send(text);
        self.tab.submit();
    }

    /// Whether the send button takes a click, as it does with something to send or a turn to stop.
    pub fn send_enabled(&self) -> bool {
        let [.., send] = buttons(self.composer());
        send.isEnabled()
    }

    /// Attaches the files at `paths` as the `+` button's panel would.
    pub fn attach_files(&self, paths: &[PathBuf]) {
        self.composer().field.attach_files(paths.to_vec());
    }

    /// What the next message takes along.
    pub fn pending_attachments(&self) -> Vec<ide_thread::Attachment> {
        self.composer().field.attachments()
    }

    /// The text of the next message's attachments from outside.
    pub fn outside_texts(&self) -> Vec<String> {
        self.composer()
            .field
            .attachments()
            .iter()
            .filter_map(|a| match a {
                ide_thread::Attachment::External { text, .. } => Some(text.clone()),
                _ => None,
            })
            .collect()
    }

    /// What the composer holds.
    pub fn composer_text(&self) -> String {
        self.composer().text()
    }

    /// Types `text` into the composer, the caret at its end, as a user would.
    pub fn type_in_composer(&self, text: &str) {
        self.composer().set_text(text);
        let end = text.encode_utf16().count();
        self.composer()
            .field
            .text_view
            .setSelectedRange(objc2_foundation::NSRange::new(end, 0));
        self.composer().field.text_did_change();
    }

    /// The completions the list shows.
    pub fn suggestion_labels(&self) -> Vec<String> {
        if self.composer().field.suggestions.is_shown() {
            ide_ui_agent_composer::probe::suggestion_labels(&self.composer().field.suggestions)
        } else {
            Vec::new()
        }
    }

    /// Whether the editor's selection is offered as context.
    pub fn has_offer(&self) -> bool {
        self.tab.state.borrow().offer().is_some()
    }

    /// How many pastes and drops still wait for their attachments to be read.
    pub fn attachments_arriving(&self) -> usize {
        ide_ui_agent_composer::probe::arrivals(&self.composer().field)
    }

    /// The attachments of the next message.
    pub fn attachment_names(&self) -> Vec<String> {
        self.composer()
            .field
            .attachments()
            .iter()
            .map(|a| match a {
                ide_thread::Attachment::Image { .. } => "image".to_string(),
                ide_thread::Attachment::File { path, .. } | ide_thread::Attachment::Selection { path, .. } => {
                    path.display().to_string()
                }
                ide_thread::Attachment::External { label, .. } => format!("{label} (external)"),
                ide_thread::Attachment::Unknown(came) => came.kind().to_owned(),
            })
            .collect()
    }

    /// The size of each picture tile above the composer's text, with the width of the picture it shows.
    pub fn thumbnails(&self) -> Vec<(objc2_foundation::NSSize, f64)> {
        fn picture(view: &objc2_app_kit::NSView) -> Option<f64> {
            if let Some(image) = view
                .downcast_ref::<objc2_app_kit::NSImageView>()
                .and_then(|v| v.image())
                .filter(|image| !image.isTemplate())
            {
                return Some(image.size().width);
            }
            view.subviews().iter().find_map(|child| picture(&child))
        }
        let chips = &self.composer().field.chips;
        chips.layoutSubtreeIfNeeded();
        chips
            .arrangedSubviews()
            .iter()
            .filter_map(|chip| picture(&chip).map(|width| (chip.frame().size, width)))
            .collect()
    }

    /// Clicks the first picture tile above the composer's text; the size the picture opens at over the tab.
    pub fn enlarge_thumbnail(&self) -> Option<objc2_foundation::NSSize> {
        fn clear_button(view: &objc2_app_kit::NSView) -> Option<Retained<objc2_app_kit::NSButton>> {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
                && button.isTransparent()
            {
                return Some(objc2::Message::retain(button));
            }
            view.subviews().iter().find_map(|child| clear_button(&child))
        }
        let button = clear_button(&self.composer().field.chips)?;
        // SAFETY: The button's target is the opener, which lives as long as the app.
        unsafe { button.performClick(None) };
        ide_ui_agent_kit::probe::enlarged()
    }

    /// The size of the picture open large over the tab, if one is.
    pub fn enlarged(&self) -> Option<objc2_foundation::NSSize> {
        ide_ui_agent_kit::probe::enlarged()
    }

    /// Menu `which`, built as a click on its button would show it.
    pub fn menu(&self, which: TabMenu) -> Retained<objc2_app_kit::NSMenu> {
        match which {
            TabMenu::Slash => self.tab.menus.slash_items(self.tab),
            TabMenu::Model => self.tab.menus.model_items(self.tab),
            TabMenu::Mode => self.tab.menus.mode_items(self.tab),
            TabMenu::History => self.tab.menus.history_items(self.tab),
            TabMenu::Remote => self.tab.menus.remote_items(self.tab),
        }
    }

    /// The menu of the rules permission request `id` could store, when it offers several.
    pub fn rule_menu(&self, id: u64) -> Option<Retained<objc2_app_kit::NSMenu>> {
        let entry = self.tab.entry(id)?;
        let ide_thread::EntryKind::PermissionRequest(request) = &entry.kind else {
            return None;
        };
        let rules = crate::requests::always_rules(&request.options);
        (rules.len() > 1).then(|| self.tab.request(entry.id.get()).rule_items(entry.id, &rules))
    }

    /// Starts the session with `program` standing in for `claude`, as `start` does once it looked for the CLI; with
    /// `None` as when it found none.
    pub fn launch_with(&self, program: Option<PathBuf>) {
        let env = crate::environment_for(self.tab.cwd(), std::time::Duration::ZERO);
        let thread = self.tab.snapshot();
        self.tab
            .launcher
            .launch(self.tab, program, env, thread, crate::checkpoint::Git::find());
    }

    /// The ids of the entries of the main timeline that `matches` picks, oldest first.
    pub fn entry_ids(&self, matches: impl Fn(&ide_thread::EntryKind) -> bool) -> Vec<u64> {
        self.tab
            .snapshot()
            .entries(&ide_thread::Lane::Main)
            .iter()
            .filter(|e| matches(&e.kind))
            .map(|e| e.id.get())
            .collect()
    }

    /// The messages waiting to be sent, by their text.
    pub fn queued(&self) -> Vec<String> {
        self.tab.state.borrow().queue().iter().map(|m| m.text.clone()).collect()
    }

    /// The rows of the queue above the composer that show.
    pub fn queue_rows(&self) -> usize {
        if self.tab.views.queue().view().isHidden() {
            0
        } else {
            self.tab.views.queue().view().arrangedSubviews().len()
        }
    }

    /// The texts and button titles of the overlay that says what keeps the session from running, while it shows.
    pub fn problem_texts(&self) -> Vec<String> {
        fn collect(view: &NSView, out: &mut Vec<String>) {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>() {
                out.push(button.title().to_string());
            } else if let Some(field) = view.downcast_ref::<objc2_app_kit::NSTextField>() {
                out.push(field.stringValue().to_string());
            }
            for child in view.subviews().iter() {
                collect(&child, out);
            }
        }
        let mut out = Vec::new();
        if !self.tab.views.problem().view().isHidden() {
            collect(self.tab.views.problem().view(), &mut out);
        }
        out
    }

    /// Clicks the button titled `title` of the overlay that says what keeps the session from running, or of the note
    /// about an untrusted workspace; whether one showed it.
    pub fn press_problem(&self, title: &str) -> bool {
        fn find(view: &NSView, title: &str) -> Option<Retained<objc2_app_kit::NSButton>> {
            if let Some(button) = view.downcast_ref::<objc2_app_kit::NSButton>()
                && button.title().to_string() == title
            {
                return Some(objc2::Message::retain(button));
            }
            view.subviews().iter().find_map(|child| find(&child, title))
        }
        let button = find(self.tab.views.problem().view(), title)
            .filter(|_| !self.tab.views.problem().view().isHidden())
            .or_else(|| {
                find(self.tab.views.trust_note().view(), title).filter(|_| self.tab.views.trust_note().is_shown())
            });
        if let Some(button) = &button {
            // SAFETY: A click without a sender, on the main thread, sends the button's action as a real click does.
            unsafe { button.performClick(None) };
        }
        button.is_some()
    }

    /// The rewind menu of prompt `id`, as a click on its button shows it.
    pub fn rewind_menu_of(&self, id: u64) -> Option<Retained<objc2_app_kit::NSMenu>> {
        let entry = self.tab().entry(id)?;
        let ide_thread::EntryKind::UserMessage(message) = &entry.kind else {
            return None;
        };
        Some(crate::rewind_actions::rewind_items(
            self.tab(),
            &entry,
            message.message_id.as_deref(),
        ))
    }

    /// Clicks the head's button for `part`, as the user would.
    pub fn press_work(&self, part: crate::work::Part) {
        // SAFETY: A click without a sender, on the main thread, sends the button's action as a real click does.
        unsafe { self.tab.views.header().work_button(part).performClick(None) };
    }

    /// Has the composer's text view do `command`, as the key bound to it does.
    pub fn composer_does(&self, command: objc2::runtime::Sel) {
        // SAFETY: The selectors the self-test sends are standard text commands a text view knows.
        let () = unsafe { objc2::msg_send![&*self.composer().field.text_view, doCommandBySelector: command] };
    }

    /// Sends the composer's text view the key with `code` and `characters`, holding `flags`, as typing it does.
    pub fn composer_key(&self, code: u16, characters: &str, flags: objc2_app_kit::NSEventModifierFlags) {
        let window = self.composer().field.text_view.window().map_or(0, |w| w.windowNumber());
        let event = objc2_app_kit::NSEvent::keyEventWithType_location_modifierFlags_timestamp_windowNumber_context_characters_charactersIgnoringModifiers_isARepeat_keyCode(
            objc2_app_kit::NSEventType::KeyDown,
            objc2_foundation::NSPoint::new(0.0, 0.0),
            flags,
            0.0,
            window,
            None,
            &ide_ui_common::util::ns(characters),
            &ide_ui_common::util::ns(characters),
            false,
            code,
        );
        if let Some(event) = event {
            self.composer().field.text_view.keyDown(&event);
        }
    }

    /// Whether the user bookmarked the session.
    pub fn is_bookmarked(&self) -> bool {
        self.tab.state.borrow().bookmarked()
    }

    /// Opens every card part with `part`, as a user would click them.
    pub fn open_all(&self, part: crate::cards::Part) {
        let ids: Vec<u64> = self
            .tab
            .snapshot()
            .entries(&ide_thread::Lane::Main)
            .iter()
            .map(|e| e.id.get())
            .collect();
        for id in ids {
            self.tab.conversation().toggle(id, part);
        }
    }
}

impl TabProbe<'_> {
    /// The badge over the conversation, while the tab follows a work order's session (E184).
    pub fn badge(&self) -> Option<String> {
        self.tab().views.header().badge()
    }

    /// The registry's session the tab started for itself.
    pub fn own_session(&self) -> Option<ide_session::SessionId> {
        self.tab()
            .state
            .borrow()
            .source()
            .tab_session()
            .map(crate::driven::Driven::id)
    }

    /// The registry's session the tab follows without having started it.
    pub fn followed_session(&self) -> Option<ide_session::SessionId> {
        self.tab().driven_session()
    }

    /// Whether a rewind waits for the agent to accept it.
    pub fn rewind_pending(&self) -> bool {
        self.tab().state.borrow().fork().is_some()
    }

    /// How many checkpoints were taken before prompts.
    pub fn checkpoint_count(&self) -> usize {
        self.tab().state.borrow().checkpoints().len()
    }

    /// How many checkpoints before prompts belong to turns that have ended.
    pub fn finished_checkpoints(&self) -> usize {
        #[cfg(feature = "checkpoints")]
        return self
            .tab()
            .state
            .borrow()
            .checkpoints()
            .values()
            .filter(|c| c.finished)
            .count();
        #[cfg(not(feature = "checkpoints"))]
        0
    }

    /// What the rewind menu of user message `id` offers, by title.
    pub fn rewind_titles(&self, id: u64) -> Vec<String> {
        let Some(entry) = self.tab().entry(id) else {
            return Vec::new();
        };
        let ide_thread::EntryKind::UserMessage(message) = &entry.kind else {
            return Vec::new();
        };
        (crate::rewind_actions::rewind_choices(self.tab(), &entry, message.message_id.as_deref()).into_iter())
            .map(|(title, _, _)| title.to_string())
            .collect()
    }

    /// Installs the missing agent as the overlay's button does, after the question.
    pub fn install_agent(&self) {
        self.tab().launcher.install_agent(self.tab());
    }

    /// Answers plan `id` as its button `what` does: approve, revise with the comments, or reject.
    pub fn plan(&self, id: u64, what: u8) {
        let _ = self.tab().request(id).plan(what);
    }
}

impl TabProbe<'_> {
    /// Opens plan `id` as a document, as its link does.
    pub fn open_plan(&self, id: u64) {
        crate::plan::open_plan(self.tab(), id);
    }

    /// Comments on the marked passage of plan `id`, in its card or `place`'s document, as "Kommentieren" does.
    pub fn plan_comment(&self, id: u64, place: u8) {
        crate::plan::plan_comment(self.tab(), id, place);
    }

    /// Keeps the comment written in the open popover of plan `id`, as its button does.
    pub fn plan_commit(&self, id: u64) {
        crate::plan::plan_commit(self.tab(), id);
    }

    /// Opens comment `note` for editing below `anchor`, as a click on it does.
    pub fn plan_edit_note(&self, note: u64, anchor: &objc2_app_kit::NSView) {
        crate::plan::plan_edit_note(self.tab(), note, anchor);
    }

    /// Removes comment `note`, as its button does.
    pub fn plan_remove_note(&self, note: u64) {
        crate::plan::plan_remove_note(self.tab(), note);
    }

    /// What revising plan `id` hands the agent: its comments, each with its passage.
    pub fn plan_feedback(&self, id: u64) -> Option<String> {
        crate::plan::plan_feedback(self.tab(), id)
    }

    /// Rewinds to before user message `id`: `what` 1 the conversation, 2 the code, 3 both.
    pub fn rewind(&self, id: u64, what: u8) {
        crate::rewind_actions::rewind(self.tab(), id, what);
    }
}
