//! What the user does in an agent tab: send, queue, attach, answer requests, pick model and mode.

use ide_ui_common::workspace_host::Files;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ide_session::RemoteControl;
use ide_thread::{Attachment, Entry, EntryKind, Status, ToolView, UserMessage};
use ide_ui_common::alert::{Alert, Role, first};
use objc2::{ClassType, MainThreadMarker, sel};
use objc2_app_kit::{NSMenu, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSView, NSWorkspace};
use objc2_foundation::{NSArray, NSDictionary, NSPoint, NSURL};
use splat_i18n::{t, tf};

use super::acp::Agent;
use super::composer::image_types;
use super::model::find_entry;
use super::tab::AgentTab;
use super::{format, style, ui};
use crate::work::Part;
use ide_ui_common::util::{main_soon, ns};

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
        let can_send = self.state.borrow().can_send(&self.composer.text());
        if can_send {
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
        let state = self.state.borrow();
        self.composer.show_running(state.running(), state.can_send(text));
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
        self.queue_view.setHidden(queue.is_empty());
    }

    /// Drops the message at `index` from the messages waiting for the running turn to end.
    pub fn remove_queued(&self, index: usize) {
        self.state.borrow_mut().remove_queued(index);
        self.refresh_queue();
    }

    pub(crate) fn remove_attachment(&self, index: usize) {
        self.state.borrow_mut().remove_attachment(index);
        self.refresh_chips();
    }

    /// Takes pictures, files and text from a web page from a paste or a drop as attachments; whether there were any.
    pub fn take_pasteboard(&self, pasteboard: &NSPasteboard) -> bool {
        let classes = NSArray::from_slice(&[NSURL::class()]);
        // SAFETY: Reading NSURL objects with no options returns NSURLs, as the class list asks.
        let urls = unsafe { pasteboard.readObjectsForClasses_options(&classes, Some(&NSDictionary::new())) };
        let paths: Vec<PathBuf> = urls
            .iter()
            .flat_map(|a| a.iter())
            .filter_map(|object| {
                let url = object.downcast_ref::<NSURL>().filter(|u| u.isFileURL())?;
                Some(PathBuf::from(url.path()?.to_string()))
            })
            .collect();
        let pictures = paths.iter().any(|p| picture_type(p).is_some());
        let mut taken = self.take_files(paths);
        if taken.is_empty() && !pictures {
            taken.extend(super::outside::web_paste(pasteboard));
        }
        if taken.is_empty() && !pictures {
            for kind in image_types() {
                if let Some(data) = pasteboard.dataForType(kind) {
                    let data = data.to_vec();
                    if !is_png(&data) {
                        self.convert(data);
                        return true;
                    }
                    taken.push(pasted_picture(data));
                    break;
                }
            }
        }
        if taken.is_empty() {
            return pictures;
        }
        self.state.borrow_mut().attach(taken);
        self.refresh_chips();
        true
    }

    /// Attaches the pasted picture `data` as PNG once the decoding service converted it, which can take seconds.
    fn convert(&self, data: Vec<u8>) {
        let key = self.key;
        self.arriving();
        let queued = ide_core::lane::WORK.ask(
            move || as_png(&data),
            move |png| {
                main_soon(move || {
                    if let Some(tab) = super::get(key) {
                        tab.arrived(png.flatten().map(|png| vec![pasted_picture(png)]));
                    }
                });
            },
        );
        if queued.is_err() {
            self.arrived(None);
        }
    }

    fn arriving(&self) {
        self.state.borrow_mut().arriving();
        self.refresh_chips();
    }

    fn arrived(&self, pictures: Option<Vec<Attachment>>) {
        if pictures.is_none() {
            ide_core::diag::report("attaching a picture", "it could not be read");
            objc2_app_kit::NSBeep();
        }
        let send = self.state.borrow_mut().arrived(pictures);
        self.refresh_chips();
        if send {
            self.submit();
        }
    }

    /// The files at `paths` as attachments, but for the pictures, which are read on the disk lane and come later.
    fn take_files(&self, paths: Vec<PathBuf>) -> Vec<Attachment> {
        let (pictures, files): (Vec<PathBuf>, Vec<PathBuf>) =
            paths.into_iter().partition(|path| picture_type(path).is_some());
        if !pictures.is_empty() {
            let (key, cwd) = (self.key, self.cwd.clone());
            let read = move || {
                let attach = |path: &PathBuf| super::outside::classify(file_attachment(path), &cwd);
                pictures.iter().map(attach).collect::<Vec<_>>()
            };
            self.arriving();
            let queued = ide_core::lane::DISK.ask(read, move |read| {
                main_soon(move || {
                    if let Some(tab) = super::get(key) {
                        tab.arrived(read);
                    }
                });
            });
            if queued.is_err() {
                self.arrived(None);
            }
        }
        let attach = |path: PathBuf| super::outside::classify(Attachment::File { path, lines: None }, &self.cwd);
        files.into_iter().map(attach).collect()
    }

    /// `+`: files and pictures from an open panel.
    pub(crate) fn attach(&self) {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(true);
        panel.setDirectoryURL(Some(&NSURL::fileURLWithPath(&ns(&self.cwd.to_string_lossy()))));
        if panel.runModal() != NSModalResponseOK {
            return;
        }
        let paths = panel
            .URLs()
            .iter()
            .filter_map(|u| u.path())
            .map(|p| PathBuf::from(p.to_string()))
            .collect();
        let picked = self.take_files(paths);
        self.state.borrow_mut().attach(picked);
        self.refresh_chips();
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
        let state = crate::host::state();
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
        let state = crate::host::state();
        self.refresh_in(&state);
        if let Some(controller) = self.controller() {
            super::changed(&state, &controller);
        }
    }

    /// Trusts the tab's workspace; its agent tabs then start their sessions again with the project's configuration
    /// (E21).
    pub(crate) fn trust_workspace(&self) {
        crate::host::host().trust(self.controller.id(), &self.cwd);
    }

    /// Starts the session again after it could not start or ended.
    pub fn retry(&self) {
        self.launcher.start(self);
    }

    /// Opens a terminal in the folder, where `claude` signs in by itself.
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
        crate::activity::show(self.key, part, anchor.unwrap_or(&fallback));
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

/// Puts `text` on the general pasteboard.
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

/// The media type of the picture at `path`, by its extension; `None` for any other file.
fn picture_type(path: &Path) -> Option<&'static str> {
    let extension = path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match extension.as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// A file as an attachment: pictures as images, read from disk, anything else as a mention of its path.
pub(super) fn file_attachment(path: &Path) -> Attachment {
    if let Some(media_type) = picture_type(path)
        && let Ok(data) = std::fs::read(path)
    {
        return Attachment::Image {
            name: path.file_name().map(|n| n.to_string_lossy().into_owned()),
            media_type: media_type.into(),
            data: data.into(),
        };
    }
    Attachment::File {
        path: path.to_path_buf(),
        lines: None,
    }
}

fn is_png(data: &[u8]) -> bool {
    data.starts_with(b"\x89PNG")
}

fn pasted_picture(png: Vec<u8>) -> Attachment {
    Attachment::Image {
        name: None,
        media_type: "image/png".into(),
        data: png.into(),
    }
}

/// Pasted picture data as PNG, converted by the sandboxed decoding service.
fn as_png(data: &[u8]) -> Option<Vec<u8>> {
    if is_png(data) {
        return Some(data.to_vec());
    }
    splat_decoder::png_of_pasted_tiff(data)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pasted_png_stays_as_it_is_and_other_pictures_are_not_decoded_in_the_app() {
        let png = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        assert_eq!(as_png(&png), Some(png.to_vec()), "PNG data stays as it is");
        let gif = [
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 0x01, 0x00, 0x01, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
            0xff, 0x21, 0xf9, 0x04, 0x01, 0x00, 0x00, 0x00, 0x00, 0x2c, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x01, 0x00,
            0x00, 0x02, 0x02, 0x44, 0x01, 0x00, 0x3b,
        ];
        assert_eq!(
            as_png(&gif),
            None,
            "a test binary has no bundle and so no decoding service, and the app converts nothing itself"
        );
        assert_eq!(as_png(b"not a picture"), None);
    }

    #[test]
    fn pictures_attach_as_images_and_other_files_as_paths() {
        let dir = ide_core::testing::scratch("attach");
        let picture = dir.join("shot.png");
        std::fs::write(&picture, [0x89, b'P', b'N', b'G']).unwrap();
        assert!(matches!(file_attachment(&picture), Attachment::Image { .. }));
        assert!(matches!(file_attachment(&dir.join("main.rs")), Attachment::File { .. }));
    }
}
