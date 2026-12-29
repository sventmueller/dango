//! The message field below the conversation, with the button that sends and stops, and above it what keeps a message
//! from going.

use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use ide_central::model::talk::Stage;
use ide_central::wire::Call;
use ide_ui_agent_composer::field::{ComposeField, ComposerSetup, Hooks, Shape};
use ide_ui_agent_kit::{State, send, stop, style, ui};
use ide_ui_common::panel::announce;
use ide_ui_common::util::{activate, guarded, pin_edges};
use ide_ui_common::{build, paint};
use objc2::rc::{Retained, Weak};
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSBox, NSButton, NSLayoutAttribute, NSStackView, NSView};
use objc2_foundation::{NSObjectProtocol, NSUUID};
use splat_i18n::t;

use super::parts;
use crate::host::{Away, ask_talk, host};

/// The field's height on one line, and at the most before it scrolls.
const GROWS: Shape = Shape::Grows { min: 20.0, max: 180.0 };

/// A message on its way; one sent again after it failed counts once.
#[derive(Clone)]
struct Going {
    once: String,
    text: String,
}

#[derive(Default)]
pub(super) struct Ivars {
    ui: OnceCell<Ui>,
    /// The message sent last, until the server took it.
    going: RefCell<Option<Going>>,
    is_busy: Cell<bool>,
    /// Whether a message can go at all.
    can: Cell<bool>,
    works: Cell<bool>,
    sent: Cell<Option<Instant>>,
    problem: RefCell<Option<String>>,
}

struct Ui {
    notes: Retained<NSStackView>,
    frame: Retained<NSBox>,
    field: Rc<ComposeField>,
    _hooks: Rc<Listens>,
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

    fn attachments_changed(&self) {}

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
        false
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
    pub(super) fn new(mtm: MainThreadMarker, kit: &Rc<State>) -> Retained<Message> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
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
        let field = ComposeField::build(mtm, setup, GROWS, ui::Pictures::default(), None);
        let hooks = Rc::new(Listens(Weak::from(self)));
        let listens: Rc<dyn Hooks> = hooks.clone();
        field.set_hooks(Rc::downgrade(&listens));
        field.set_label(placeholder);
        let send = send::button(mtm, self, sel!(ideHubSend:));
        let row = ui::row(mtm, 8.0, &[&field.editor, &send]);
        row.setAlignment(NSLayoutAttribute::Bottom);
        ui::keep_spacing(&row, 8.0);
        let insets = ui::insets(7.0, 14.0, 7.0, 7.0);
        let frame = ui::framed_kept(mtm, &row, &paint::border(), Some(&paint::raised()), 18.0, insets);
        let notes = ui::column(mtm, 4.0, &[]);
        let column = ui::column(mtm, 8.0, &[&notes, &frame]);
        self.addSubview(&column);
        pin_edges(&column, self);
        activate([field
            .editor
            .centerYAnchor()
            .constraintEqualToAnchor(&row.centerYAnchor())]);
        Ui {
            notes,
            frame,
            field,
            _hooks: hooks,
            send,
        }
    }

    /// Follows what the tab shows and whether the agent works.
    pub(super) fn follow(&self, stage: &Stage, away: Option<&Away>, works: bool) {
        self.ivars().can.set(*stage == Stage::Talks);
        self.ivars().works.set(works);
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

    /// Whether the button stops the agent now rather than sends.
    fn stops(&self) -> bool {
        self.ivars().works.get() && self.text().trim().is_empty()
    }

    fn show_button(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let can_send = self.ivars().can.get() && !self.ivars().is_busy.get() && !self.text().trim().is_empty();
        let stops = self.stops();
        send::show(&ui.send, stops, stops || can_send);
        send::fit(&ui.send);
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
            send::fit(&ui.send);
        }
    }

    /// Sends what stands in the field, which empties once the server took it.
    fn submit(&self) {
        let text = self.text().trim().to_owned();
        if !text.is_empty() {
            self.say(text);
        }
    }

    /// Says `text` as the user.
    pub(super) fn say(&self, text: String) {
        if !self.ivars().can.get() || self.ivars().is_busy.replace(true) {
            return;
        }
        let again = self.ivars().going.take().filter(|going| going.text == text);
        let going = again.unwrap_or_else(|| Going {
            once: NSUUID::new().UUIDString().to_string(),
            text,
        });
        self.ivars().going.replace(Some(going.clone()));
        self.ivars().problem.replace(None);
        self.show_button();
        let me = Weak::from(self);
        let call = Call::Say {
            once: going.once,
            text: going.text.clone(),
            project: None,
            spoken: false,
        };
        ask_talk(call, move |done| {
            if let Some(me) = me.load() {
                me.said(&going.text, done.err().map(|why| why.0));
            }
        });
    }

    /// The server took `text`, or did not for the reason `problem`; then it stays in the field.
    fn said(&self, text: &str, problem: Option<String>) {
        self.ivars().is_busy.set(false);
        if let Some(why) = &problem {
            announce(self.mtm(), why);
        } else {
            self.ivars().going.replace(None);
            self.ivars().sent.set(Some(Instant::now()));
            if let Some(ui) = self.ivars().ui.get().filter(|_| self.text().trim() == text) {
                ui.field.clear();
            }
            self.to_end();
        }
        self.ivars().problem.replace(problem);
        crate::talk_changed();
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
