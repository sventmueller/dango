//! The message field below the conversation, laid out as the composer of the agent tabs: what is attached, the text with
//! the microphone, and below it the buttons that attach and that send or stop. Above it stands what keeps a message from
//! going.

mod files;
mod sending;

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use ide_central::model::talk::{Conversation, Stage};
use ide_central::wire::Call;
use ide_ui_agent_composer::DictatedField;
use ide_ui_agent_composer::field::{ComposeField, ComposerSetup, Hooks, Shape};
use ide_ui_agent_kit::{State, send, stop, style, ui};
use ide_ui_common::util::{activate, guarded, ns, pin_edges};
use ide_ui_common::workspace_host::{Notices, Workspace, WorkspaceId};
use ide_ui_common::{build, paint};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSAccessibility, NSBox, NSButton, NSProgressIndicator, NSStackView, NSView};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::parts;
use crate::host::{Away, ask_talk, host};
use sending::Going;

/// The field's height on one line, and at the most before it scrolls.
const GROWS: Shape = Shape::Grows { min: 20.0, max: 180.0 };

#[derive(Default)]
pub(super) struct Ivars {
    /// The window whose tab it is.
    workspace: Cell<Option<WorkspaceId>>,
    ui: OnceCell<Ui>,
    /// The message sent last, until the server took it.
    going: RefCell<Option<Going>>,
    is_busy: Cell<bool>,
    /// Whether a message can go at all.
    can: Cell<bool>,
    works: Cell<bool>,
    /// Whether the server takes files with a message.
    takes_files: Cell<bool>,
    sent: Cell<Option<Instant>>,
    problem: RefCell<Option<String>>,
}

struct Ui {
    notes: Retained<NSStackView>,
    frame: Retained<NSBox>,
    field: Rc<ComposeField>,
    _hooks: Rc<Listens>,
    attach: Retained<NSButton>,
    /// Turns while a message with files is on its way.
    upload: Retained<NSProgressIndicator>,
    send: Retained<NSButton>,
}

struct Listens(Weak<Message>);

impl Listens {
    fn on(&self, act: impl FnOnce(&Message)) {
        if let Some(message) = self.0.load() {
            act(&message);
        }
    }
}

impl Hooks for Listens {
    fn text_changed(&self) {
        self.on(Message::show_button);
    }

    fn attachments_changed(&self) {
        self.on(Message::show_button);
    }

    fn submit(&self) {
        self.on(Message::submit);
    }

    fn focused(&self, focused: bool) {
        self.on(|message| message.show_focus(focused));
    }

    fn escape(&self) {
        self.on(|message| {
            if stop::stop_key_pressed(message.mtm()) {
                message.stop();
            }
        });
    }

    fn takes_attachments(&self) -> bool {
        self.0.load().is_some_and(|message| message.ivars().takes_files.get())
    }
}

impl DictatedField for Listens {
    fn notice(&self, text: &str) -> bool {
        let workspace = self.0.load().and_then(|message| message.ivars().workspace.get());
        let workspace = workspace.and_then(Workspace::open);
        workspace.inspect(|workspace| workspace.show_notice(text)).is_some()
    }

    fn is_open(&self) -> bool {
        self.0.load().is_some()
    }

    fn changed(&self) {
        self.on(Message::show_button);
    }

    fn send(&self) {
        self.on(Message::submit_typed);
    }
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `Message` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEHubMessage"]
    #[ivars = Ivars]
    pub(super) struct Message;

    unsafe impl NSObjectProtocol for Message {}

    impl Message {
        #[unsafe(method(ideHubSend:))]
        fn send_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if !self.stops() {
                    self.submit();
                } else if !stop::too_soon_after_send(self.ivars().sent.get(), Instant::now()) {
                    self.stop();
                }
            });
        }

        #[unsafe(method(ideHubAttach:))]
        fn attach_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ivars().ui.get() {
                    ui.field.attach();
                    ui.field.take_focus();
                }
            });
        }

        #[unsafe(method(ideHubServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(ideHubChooseAgent:))]
        fn choose_agent(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(window) = self.window() {
                    crate::settings::set_up(&window);
                }
            });
        }
    }
);

impl Message {
    /// The field of the tab in the window `workspace`.
    pub(super) fn new(mtm: MainThreadMarker, kit: &Rc<State>, workspace: WorkspaceId) -> Retained<Message> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            workspace: Cell::new(Some(workspace)),
            ..Ivars::default()
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<Message> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().ui.set(this.build(mtm, kit));
        this.show_button();
        this
    }

    fn build(&self, mtm: MainThreadMarker, kit: &Rc<State>) -> Ui {
        let placeholder = t("Nachricht an die Zentrale");
        let setup = ComposerSetup {
            cwd: ide_core::paths::home(),
            kit: Rc::clone(kit),
            workspace: None,
            return_sends: true,
            placeholder: placeholder.into(),
            outside_as_files: true,
            markdown: false,
        };
        let mic = ide_ui_agent_composer::host::host().dictation(mtm);
        let field = ComposeField::build(mtm, setup, GROWS, ui::Pictures::default(), mic);
        let hooks = Rc::new(Listens(Weak::from(self)));
        let listens: Rc<dyn Hooks> = hooks.clone();
        field.set_hooks(Rc::downgrade(&listens));
        field.set_label(placeholder);
        let attach = ui::symbol_button(
            mtm,
            "plus",
            t("Dateien oder Bilder anhängen"),
            style::chat(13.0),
            self,
            sel!(ideHubAttach:),
            0,
        );
        let upload = ui::spinner(mtm);
        upload.setHidden(true);
        upload.setAccessibilityLabel(Some(&ns(t("Anhänge werden gesendet …"))));
        let send = send::button(mtm, self, sel!(ideHubSend:));
        let footer = ui::row(mtm, 8.0, &[&attach, &ui::spacer(mtm), &upload, &send]);
        let parts = ui::column(mtm, 8.0, &[&field.chips, &field.editor, &footer]);
        for stack in [&footer, &parts] {
            ui::keep_spacing(stack, 8.0);
        }
        let insets = ui::insets(10.0, 12.0, 8.0, 10.0);
        let frame = ui::framed_kept(mtm, &parts, &paint::border(), Some(&paint::raised()), 10.0, insets);
        ui::group(&frame, t("Eingabe"));
        if let Some(mic) = &field.mic {
            footer.insertArrangedSubview_atIndex(&mic.line, 1);
            activate([mic
                .button
                .centerXAnchor()
                .constraintEqualToAnchor(&send.centerXAnchor())]);
            let dictated: Rc<dyn DictatedField> = Rc::new(Listens(Weak::from(self)));
            ide_ui_agent_composer::host::host().dictate_into(mic, &field.text_view, dictated);
        }
        let notes = ui::column(mtm, 4.0, &[]);
        let column = ui::column(mtm, 8.0, &[&notes, &frame]);
        self.addSubview(&column);
        pin_edges(&column, self);
        Ui {
            notes,
            frame,
            field,
            _hooks: hooks,
            attach,
            upload,
            send,
        }
    }

    /// Follows what the tab shows, whether the agent works and what the server takes.
    pub(super) fn follow(&self, stage: &Stage, away: Option<&Away>, talk: &Conversation) {
        self.ivars().can.set(*stage == Stage::Talks);
        self.ivars().works.set(talk.works);
        self.ivars().takes_files.set(talk.takes_files);
        if let Some(ui) = self.ivars().ui.get() {
            ui.attach.setEnabled(talk.takes_files);
        }
        self.show_notes(stage, away);
        self.show_button();
    }

    /// Says above the field why nothing can be sent, or why the last message was not.
    fn show_notes(&self, stage: &Stage, away: Option<&Away>) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let mtm = self.mtm();
        build::clear(&ui.notes);
        let line = |symbol: &str, words: &str, fails: bool| {
            let tint = if fails { paint::red() } else { paint::icon_muted() };
            let words = parts::wrapping(mtm, words, &style::chat_small(), &paint::text_muted());
            let line = parts::with_symbol(mtm, (symbol, &tint), &words);
            ui::add_full_width(&ui.notes, &line);
            line
        };
        match stage {
            Stage::Away => {
                let Some(away) = away else { return };
                let own = t("Der Server ist nicht erreichbar. Nachrichten gehen erst wieder, wenn er da ist.");
                let row = line(away.symbol, crate::away::text(away, own), false);
                if away.leads {
                    let link = ui::link(mtm, crate::away::title(), self, sel!(ideHubServers:), 0);
                    ui::hug(&link);
                    row.addArrangedSubview(&link);
                }
            }
            Stage::Refuses(why) => {
                line("info.circle", why, false);
            }
            Stage::SetUp => {
                let row = line(
                    "person.crop.circle.badge.questionmark",
                    t("Niemand antwortet, solange kein Agent gewählt ist."),
                    false,
                );
                let link = ui::link(mtm, t("Einrichten …"), self, sel!(ideHubChooseAgent:), 0);
                ui::hug(&link);
                row.addArrangedSubview(&link);
            }
            Stage::Reads | Stage::Talks => {}
        }
        if let Some(why) = &*self.ivars().problem.borrow() {
            line("exclamationmark.triangle", why, true);
        }
        ui.notes.setHidden(ui.notes.arrangedSubviews().is_empty());
    }

    fn text(&self) -> String {
        self.ivars().ui.get().map(|ui| ui.field.text()).unwrap_or_default()
    }

    /// Whether there is anything to send, which the text of a running dictation will be.
    fn has_content(&self) -> bool {
        let Some(ui) = self.ivars().ui.get() else { return false };
        !ui.field.text().trim().is_empty()
            || ui.field.has_attachments()
            || ide_ui_agent_composer::host::host().is_dictating(&ui.field.text_view)
    }

    /// Whether the button stops the agent now rather than sends.
    fn stops(&self) -> bool {
        self.ivars().works.get() && !self.has_content()
    }

    /// Ends a dictation into the field, which sends once its text is in; whether one ran.
    fn send_dictation(&self) -> bool {
        let ui = self.ivars().ui.get();
        ui.is_some_and(|ui| ide_ui_agent_composer::host::host().send_dictation(&ui.field.text_view))
    }

    fn show_button(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let can_send = self.ivars().can.get() && !self.ivars().is_busy.get() && self.has_content();
        let stops = self.stops();
        send::show(&ui.send, stops, stops || can_send);
        send::fit(&ui.send);
    }

    fn show_upload(&self, runs: bool) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.upload.setHidden(!runs);
        }
    }

    fn show_focus(&self, focused: bool) {
        if let Some(ui) = self.ivars().ui.get() {
            let color = if focused { paint::accent() } else { paint::border() };
            ui.frame.setBorderColor(&color);
        }
    }

    pub(super) fn take_focus(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.take_focus();
        }
    }

    pub(super) fn text_size_changed(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.text_size_changed();
            ui.field.refresh_chips();
            ui::resize_symbol(&ui.attach, style::chat(13.0));
            send::fit(&ui.send);
        }
    }

    /// Follows the conversation from here on, wherever the user had scrolled to.
    fn to_end(&self) {
        // SAFETY: Asking a view for its superview on the main thread, where views live.
        let hub = unsafe { self.superview() }.and_then(|view| view.downcast::<super::HubView>().ok());
        if let Some(hub) = hub {
            hub.scroll_to_end();
        }
    }

    fn stop(&self) {
        if !self.ivars().works.get() || host().is_away() {
            return;
        }
        let me = Weak::from(self);
        ask_talk(Call::StopTalk {}, move |done| {
            if let (Some(me), Err(why)) = (me.load(), done) {
                me.ivars().problem.replace(Some(why.0));
                crate::talk_changed();
            }
        });
    }
}

#[cfg(feature = "selftest")]
impl Message {
    /// Writes `text` into the field and presses Return there.
    pub(super) fn send_as_user(&self, text: &str) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.set_text(text);
            self.submit();
        }
    }

    /// Attaches the file at `path` as the open panel does; whether the button for that can be used.
    pub(super) fn attach_as_user(&self, path: std::path::PathBuf) -> bool {
        self.ivars().ui.get().is_some_and(|ui| {
            ui.field.attach_files(vec![path]);
            ui.attach.isEnabled()
        })
    }

    /// How many attachments wait in the field.
    pub(super) fn attached(&self) -> usize {
        let ui = self.ivars().ui.get();
        ui.map_or(0, |ui| ui.field.attachments().len())
    }

    /// Empties the field; whether it shows its placeholder then.
    pub(super) fn clear(&self) -> bool {
        if let Some(ui) = self.ivars().ui.get() {
            ui.field.set_text("");
        }
        crate::probe::shows_label(self, t("Nachricht an die Zentrale"))
    }

    /// Presses the button beside the field.
    pub(super) fn press(&self) {
        self.ivars().sent.set(None);
        if self.stops() { self.stop() } else { self.submit() }
    }
}
