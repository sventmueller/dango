//! The tab of a draft, laid out like a mail window: how it stands, recipients, subject, connection and text to read and
//! change, its attachments, and the buttons that send it or throw it away. Every change goes to the server soon after
//! it was made; one that could not stays with the app, so closing the tab loses nothing.

mod attachments;
#[cfg(feature = "selftest")]
mod selftest_probe;
mod sending;
mod views;

use std::cell::{Cell, OnceCell, RefCell};
use std::path::PathBuf;
use std::time::Duration;

use ide_central::drafts::{FILES, Undone, room};
use ide_central::model::draft::{self as model, Editing};
use ide_central::wire::{Call, Draft, DraftDeed, DraftState, Drafts};
use ide_core::explain::Explained;
use ide_ui_common::alert::{Alert, Role, first};
use ide_ui_common::build::place_of;
use ide_ui_common::panel::announce;
use ide_ui_common::util::{Observation, guarded, ns, observe};
use ide_ui_common::workspace_host::{Tabs, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSModalResponseOK, NSOpenPanel, NSPasteboard, NSPasteboardTypeString, NSTextDelegate,
    NSTextFieldDelegate, NSTextView, NSTextViewDelegate, NSView, NSWindow,
};
use objc2_foundation::{NSNotification, NSObjectNSDelayedPerforming, NSObjectProtocol, NSSize, NSString};
use splat_i18n::t;

use crate::host::{ask, host};
use sending::Sending;
use views::Ui;

/// How long the user's typing waits before the server gets it.
const SOON: Duration = Duration::from_millis(900);

/// What the key of a draft's tab begins with.
pub(crate) const KEY: &str = "central-draft:";

/// The key of the tab of `draft`.
pub(crate) fn key(draft: &str) -> String {
    format!("{KEY}{draft}")
}

/// What the user asked for, which waits until the server has their text.
enum Next {
    /// The draft as it showed when they pressed "Senden".
    Send(Box<Draft>),
    Attach(Vec<PathBuf>),
    Detach(String),
}

pub struct Ivars {
    window: Workspace,
    id: String,
    ui: OnceCell<Ui>,
    draft: RefCell<Option<Draft>>,
    editing: RefCell<Option<Editing>>,
    next: RefCell<Option<Next>>,
    /// An answer of the server is on its way.
    is_busy: Cell<bool>,
    sending: Cell<Sending>,
    /// Files the user picked are read and go to the server, one after the other.
    attaches: Cell<bool>,
    /// The user is asked whether to throw it away, and nothing they wrote may make it another one meanwhile.
    asks: Cell<bool>,
    /// The user sent it and it came back, so its note says why.
    tried: Cell<bool>,
    /// The server has it no more.
    is_gone: Cell<bool>,
    /// The user threw it away, which closes the tab.
    drops: Cell<bool>,
    saves_soon: Cell<bool>,
    /// The server did not take the text, which goes there again only once the user did something.
    is_refused: Cell<bool>,
    problem: RefCell<Option<String>>,
    changes: OnceCell<Vec<Observation>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `DraftView` does not implement Drop; objc2 drops its ivars.
    /// A draft the user reads, changes and sends.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralDraft"]
    #[ivars = Ivars]
    pub struct DraftView;

    unsafe impl NSObjectProtocol for DraftView {}

    unsafe impl NSControlTextEditingDelegate for DraftView {
        #[unsafe(method(controlTextDidChange:))]
        fn control_text_did_change(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }

        #[unsafe(method(controlTextDidEndEditing:))]
        fn control_text_did_end(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }
    }

    unsafe impl NSTextFieldDelegate for DraftView {}

    unsafe impl NSTextDelegate for DraftView {
        #[unsafe(method(textDidChange:))]
        fn text_did_change(&self, _notification: &NSNotification) {
            guarded((), || self.edited());
        }
    }

    unsafe impl NSTextViewDelegate for DraftView {}

    impl DraftView {
        #[unsafe(method(setFrameSize:))]
        fn set_frame_size(&self, size: NSSize) {
            // SAFETY: The superclass's implementation, with this method's signature.
            let _: () = unsafe { msg_send![super(self), setFrameSize: size] };
            guarded((), || {
                if let Some(ui) = self.ivars().ui.get() {
                    ui.follow_width(size.width);
                }
            });
        }

        /// The tab closes or its window goes: what was typed goes to the server at once.
        #[unsafe(method(viewWillMoveToWindow:))]
        fn will_move(&self, window: Option<&NSWindow>) {
            guarded((), || {
                if window.is_none() {
                    self.save();
                }
            });
        }

        #[unsafe(method(ideDraftSend:))]
        fn send_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.send());
        }

        #[unsafe(method(ideDraftAttach:))]
        fn attach_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.pick_files());
        }

        #[unsafe(method(ideDraftDetach:))]
        fn detach_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(file) = place_of(sender).and_then(|place| self.attachment(place)) {
                    self.then(Next::Detach(file.id));
                }
            });
        }

        #[unsafe(method(ideDraftSaveFile:))]
        fn save_file_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(file) = place_of(sender).and_then(|place| self.attachment(place)) {
                    attachments::save(self, &file);
                }
            });
        }

        #[unsafe(method(ideDraftDiscard:))]
        fn discard_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ask_to_discard());
        }

        #[unsafe(method(ideDraftCopy:))]
        fn copy_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.copy_text());
        }

        #[unsafe(method(ideDraftServers:))]
        fn servers_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || host().show_servers());
        }

        #[unsafe(method(ideDraftTheirs:))]
        fn theirs_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.settle_outrun(false));
        }

        #[unsafe(method(ideDraftMine:))]
        fn mine_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.settle_outrun(true));
        }

        #[unsafe(method(ideDraftSaveSoon))]
        fn save_soon_action(&self) {
            guarded((), || {
                self.ivars().saves_soon.set(false);
                self.save();
            });
        }
    }
);

/// What the user can do with the draft from the menus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftCommand {
    Send,
    Attach,
    Discard,
}

impl DraftView {
    pub(crate) fn new(mtm: MainThreadMarker, window: Workspace, id: String) -> Retained<DraftView> {
        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            id,
            ui: OnceCell::new(),
            draft: RefCell::default(),
            editing: RefCell::default(),
            next: RefCell::default(),
            is_busy: Cell::default(),
            sending: Cell::default(),
            attaches: Cell::default(),
            asks: Cell::default(),
            tried: Cell::default(),
            is_gone: Cell::default(),
            drops: Cell::default(),
            saves_soon: Cell::default(),
            is_refused: Cell::default(),
            problem: RefCell::default(),
            changes: OnceCell::new(),
        });
        // SAFETY: NSView's plain initializer, called once on the newly allocated view.
        let this: Retained<DraftView> = unsafe { msg_send![super(this), init] };
        this.setFrame(ide_ui_common::style::START_FRAME);
        let _ = this.ivars().ui.set(Ui::new(mtm, &this));
        let me = Weak::from(&*this);
        let follow = |act: fn(&DraftView)| {
            let me = me.clone();
            move |_: &NSNotification| {
                if let Some(me) = me.load() {
                    act(&me);
                }
            }
        };
        let _ = this.ivars().changes.set(vec![
            observe(
                mtm,
                &NSString::from_str(crate::DRAFTS_CHANGED),
                None,
                follow(DraftView::read),
            ),
            observe(mtm, &NSString::from_str(crate::CHANGED), None, follow(DraftView::show)),
        ]);
        this.show();
        this.read();
        this
    }

    fn read(&self) {
        if host().is_away() {
            return;
        }
        let then = self.ivars().sending.get();
        self.ask(Call::Drafts {}, move |me| {
            let before = me.ivars().sending.get();
            me.ivars().sending.set(before.read(then));
            if me.ivars().sending.get() != before {
                me.show();
            }
        });
    }

    /// Asks `call`, shows what the server says of the draft then and runs `then`.
    fn ask(&self, call: Call, then: impl FnOnce(&DraftView) + 'static) {
        let me = Weak::from(self);
        ask::<Drafts>(call, move |answer| {
            let Some(me) = me.load() else { return };
            match answer {
                Ok(drafts) => {
                    me.take(drafts);
                    then(&me);
                }
                Err(why) => me.fail(why),
            }
        });
    }

    /// Does `deed` with what shows, one after the other.
    fn act(&self, call: Call, then: impl FnOnce(&DraftView) + 'static) {
        self.ivars().is_busy.set(true);
        self.ivars().problem.replace(None);
        self.show();
        let me = Weak::from(self);
        ask::<Drafts>(call, move |answer| {
            let Some(me) = me.load() else { return };
            me.ivars().is_busy.set(false);
            match answer {
                Ok(drafts) => {
                    me.take(drafts);
                    then(&me);
                    me.go_on();
                }
                Err(why) => {
                    let waited = matches!(me.ivars().next.take(), Some(Next::Send(_)));
                    let sending = &me.ivars().sending;
                    sending.set(sending.get().failed(waited));
                    me.ivars().attaches.set(false);
                    me.ivars().drops.set(false);
                    me.ivars().is_refused.set(true);
                    if let Some(editing) = me.ivars().editing.borrow_mut().as_mut() {
                        editing.refused();
                    }
                    me.fail(why);
                    // It may have been changed elsewhere, which the refusal says and the draft shows.
                    me.read();
                }
            }
        });
    }

    fn fail(&self, why: Explained) {
        announce(self.mtm(), &why.0);
        self.ivars().problem.replace(Some(why.0));
        self.show();
    }

    fn take(&self, drafts: Drafts) {
        let ivars = self.ivars();
        let found = drafts.drafts.into_iter().find(|draft| draft.id == ivars.id);
        ivars.is_gone.set(found.is_none());
        if found.is_none() && ivars.drops.get() {
            host().keep_edits(&ivars.id, None);
            if let Some(tab) = ivars.window.tab_with_key(&key(&ivars.id)) {
                ivars.window.tab_closes_itself(tab);
            }
            return;
        }
        if let Some(draft) = found {
            {
                let mut editing = ivars.editing.borrow_mut();
                let editing =
                    editing.get_or_insert_with(|| host().edits(&ivars.id).unwrap_or_else(|| Editing::of(&draft)));
                editing.follow(&draft);
                if draft.state != DraftState::Open {
                    // What was sent is what the server has, whatever was typed since.
                    editing.give_up(&draft);
                }
            }
            if let Some(tab) = ivars.window.tab_with_key(&key(&ivars.id)) {
                ivars.window.set_tab_title(tab, &model::title(&draft));
            }
            ivars.draft.replace(Some(draft));
        }
        self.keep();
        self.show();
        if !ivars.is_refused.get() {
            self.save_soon();
        }
    }

    /// Has the app keep what the server does not have.
    fn keep(&self) {
        let editing = self.ivars().editing.borrow();
        let Some(editing) = editing.as_ref() else { return };
        host().keep_edits(&self.ivars().id, editing.is_edited().then(|| editing.clone()));
    }

    fn show(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.show(self);
        }
    }

    /// The user changed something.
    fn edited(&self) {
        let ivars = self.ivars();
        let Some(ui) = ivars.ui.get().filter(|_| !ivars.sending.get().locks()) else {
            return;
        };
        {
            let mut editing = ivars.editing.borrow_mut();
            let Some(editing) = editing.as_mut() else { return };
            let now = ui.written(&editing.now);
            if now == editing.now {
                return;
            }
            editing.now = now;
        }
        self.keep();
        ivars.is_refused.set(false);
        ui.show_buttons(self);
        self.save_soon();
    }

    fn save_soon(&self) {
        let is_edited = (self.ivars().editing.borrow().as_ref()).is_some_and(Editing::is_edited);
        if !is_edited || host().is_away() || self.ivars().saves_soon.replace(true) {
            return;
        }
        let object: &NSObject = self;
        // SAFETY: A selector without arguments that this class answers; the run loop retains the view until the call.
        unsafe { object.performSelector_withObject_afterDelay(sel!(ideDraftSaveSoon), None, SOON.as_secs_f64()) };
    }

    /// Sends what the user changed to the server, if anything waits and may go.
    fn save(&self) -> bool {
        let ivars = self.ivars();
        if ivars.is_busy.get() || ivars.is_gone.get() || ivars.asks.get() || host().is_away() {
            return false;
        }
        let call = {
            let draft = self.ivars().draft.borrow();
            let mut editing = self.ivars().editing.borrow_mut();
            draft
                .as_ref()
                .zip(editing.as_mut())
                .and_then(|(draft, editing)| editing.save(draft))
        };
        let Some(call) = call else { return false };
        self.act(call, |_| {});
        true
    }

    /// Does `next` once the server has what shows.
    fn then(&self, next: Next) {
        if self.may_write() && !self.ivars().attaches.get() {
            self.ivars().next.replace(Some(next));
            self.go_on();
        }
    }

    fn go_on(&self) {
        if self.ivars().is_busy.get() || self.ivars().next.borrow().is_none() || self.save() {
            return;
        }
        let Some(next) = self.ivars().next.take() else { return };
        let Some(draft) = self.ivars().draft.borrow().clone() else {
            return;
        };
        let deed = |what| model::deed(&draft, draft.revision, what);
        match next {
            Next::Detach(attachment) => self.act(deed(DraftDeed::Detach { attachment }), |_| {}),
            Next::Attach(paths) => self.attach(&draft, paths),
            Next::Send(seen) => {
                let call = (self.ivars().editing.borrow().as_ref())
                    .filter(|_| model::sends_same(&seen, &draft))
                    .and_then(|editing| editing.send(&draft));
                match call {
                    Some(call) => self.act(call, |me| {
                        me.ivars().sending.set(Sending::No);
                        me.ivars().tried.set(true);
                        me.show();
                        me.tell_end();
                    }),
                    None => {
                        self.ivars().sending.set(Sending::No);
                        self.fail(Explained(
                            t("Der Entwurf wurde inzwischen geändert und nicht gesendet. Lies ihn noch einmal.")
                                .to_owned(),
                        ));
                    }
                }
            }
        }
    }

    /// Reads the first of `paths` on this Mac and puts it with `draft`, then the others.
    fn attach(&self, draft: &Draft, mut paths: Vec<PathBuf>) {
        let ivars = self.ivars();
        ivars.attaches.set(!paths.is_empty());
        if paths.is_empty() {
            return self.show();
        }
        let is_too_many = draft.attachments.len() + paths.len() > FILES;
        let room = match room(draft) {
            Ok(room) if !is_too_many => room,
            _ => {
                ivars.attaches.set(false);
                return self.fail(Explained(Undone::Files.to_string()));
            }
        };
        ivars.is_busy.set(true);
        ivars.problem.replace(None);
        self.show();
        attachments::read(self, paths.remove(0), room, move |me, file| {
            me.ivars().is_busy.set(false);
            let draft = me.ivars().draft.borrow().clone();
            match (file, draft.filter(|draft| draft.state == DraftState::Open)) {
                (Ok(file), Some(draft)) => {
                    let (name, content) = (file.name, file.content);
                    let deed = model::deed(&draft, draft.revision, DraftDeed::Attach { name, content });
                    me.act(deed, move |me| {
                        me.ivars().next.replace(Some(Next::Attach(paths)));
                    });
                }
                (file, _) => {
                    me.ivars().attaches.set(false);
                    match file {
                        Ok(_) => me.show(),
                        Err(why) => me.fail(why),
                    }
                    me.save_soon();
                }
            }
        });
    }

    /// Has VoiceOver say what came of sending it.
    fn tell_end(&self) {
        let notice = self.notice().map(|notice| notice.text);
        if let Some(words) = notice {
            announce(self.mtm(), &words);
        }
    }

    fn notice(&self) -> Option<model::Notice> {
        let draft = self.ivars().draft.borrow();
        let draft = draft.as_ref()?;
        model::notice(draft, self.ivars().tried.get(), &crate::written::written(draft.at).date)
    }

    /// Whether the user can change it now.
    fn may_write(&self) -> bool {
        let is_open = (self.ivars().draft.borrow().as_ref()).is_some_and(|draft| draft.state == DraftState::Open);
        is_open && !self.ivars().is_gone.get() && !self.ivars().sending.get().locks()
    }

    fn may_send(&self) -> bool {
        let draft = self.ivars().draft.borrow();
        let editing = self.ivars().editing.borrow();
        let may = draft
            .as_ref()
            .zip(editing.as_ref())
            .is_some_and(|(draft, editing)| editing.may_send(draft));
        may && self.may_write() && !self.ivars().attaches.get() && !host().is_away()
    }

    /// Whether files can come and go now.
    fn may_attach(&self) -> bool {
        self.may_write() && !self.ivars().attaches.get()
    }

    /// Ends typing in a field, whose editor would go on taking keys after the field was locked.
    fn end_field(&self) {
        let Some(window) = self.window() else { return };
        let responder = window.firstResponder();
        let editor = responder.and_then(|responder| responder.downcast::<NSTextView>().ok());
        if editor.is_some_and(|editor| editor.isFieldEditor() && editor.isDescendantOf(self)) {
            window.makeFirstResponder(None);
        }
    }

    /// Sends it just as it shows at this moment.
    pub(crate) fn send(&self) {
        self.edited();
        if !self.may_send() {
            return;
        }
        self.end_field();
        if !self.may_send() {
            return;
        }
        let seen = {
            let draft = self.ivars().draft.borrow();
            let editing = self.ivars().editing.borrow();
            draft
                .as_ref()
                .zip(editing.as_ref())
                .map(|(draft, editing)| editing.shown(draft))
        };
        if let Some(seen) = seen {
            self.ivars().tried.set(false);
            self.ivars().next.replace(Some(Next::Send(Box::new(seen))));
            self.ivars().sending.set(Sending::Runs);
            self.go_on();
            self.show();
        }
    }

    fn pick_files(&self) {
        let Some(window) = self.window().filter(|_| self.may_attach()) else {
            return;
        };
        let panel = NSOpenPanel::openPanel(self.mtm());
        panel.setCanChooseFiles(true);
        panel.setCanChooseDirectories(false);
        panel.setAllowsMultipleSelection(true);
        panel.setPrompt(Some(&ns(t("Anhängen"))));
        let (me, picked) = (Weak::from(self), panel.clone());
        let chosen = block2::RcBlock::new(move |answer| {
            guarded((), || {
                let Some(me) = me.load().filter(|_| answer == NSModalResponseOK) else {
                    return;
                };
                let urls = picked.URLs();
                let paths = urls.iter().filter_map(|url| url.path());
                let paths = paths.map(|path| PathBuf::from(path.to_string()));
                me.then(Next::Attach(paths.collect()));
            });
        });
        panel.beginSheetModalForWindow_completionHandler(&window, &chosen);
    }

    fn attachment(&self, place: usize) -> Option<ide_central::wire::DraftAttachment> {
        self.ivars().draft.borrow().as_ref()?.attachments.get(place).cloned()
    }

    fn may_discard(&self) -> bool {
        let draft = self.ivars().draft.borrow();
        let stands = draft
            .as_ref()
            .is_some_and(|draft| matches!(draft.state, DraftState::Open | DraftState::Unclear));
        stands && !self.ivars().is_gone.get() && !self.ivars().is_busy.get() && !host().is_away()
    }

    /// Asks before what the server holds is deleted, and deletes only the draft as it stood when the question came.
    fn ask_to_discard(&self) {
        let draft = self.ivars().draft.borrow().clone();
        let Some(draft) = draft.filter(|_| self.may_discard() && !self.ivars().asks.get()) else {
            return;
        };
        if !model::asks_before_discard(&draft) {
            return self.discard(draft.revision);
        }
        let Some(window) = self.window() else { return };
        self.ivars().asks.set(true);
        let me = Weak::from(self);
        Alert::new(self.mtm(), t("Diesen Entwurf verwerfen?"))
            .warning()
            .informative(t("Text und Anhänge werden gelöscht. Das lässt sich nicht widerrufen."))
            .button(t("Verwerfen"), Role::Destructive)
            .button(t("Abbrechen"), Role::CancelOnReturn)
            .sheet(&window, move |response| {
                let Some(me) = me.load() else { return };
                me.ivars().asks.set(false);
                if first(response) {
                    me.discard(draft.revision);
                } else {
                    me.save_soon();
                }
            });
    }

    /// Throws the draft away as the user saw it at `revision`; the server refuses that for any other.
    fn discard(&self, revision: u64) {
        let draft = self.ivars().draft.borrow().clone();
        if let Some(draft) = draft.filter(|_| self.may_discard()) {
            self.ivars().drops.set(true);
            self.act(model::deed(&draft, revision, DraftDeed::Discard {}), |_| {});
        }
    }

    fn copy_text(&self) {
        let editing = self.ivars().editing.borrow();
        if let Some(editing) = editing.as_ref() {
            let board = NSPasteboard::generalPasteboard();
            board.clearContents();
            board.setString_forType(&ns(&editing.now.text), ide_ui_common::constant!(NSPasteboardTypeString));
        }
    }

    /// The user decided between their text and the one from elsewhere.
    fn settle_outrun(&self, keeps: bool) {
        {
            let draft = self.ivars().draft.borrow();
            let mut editing = self.ivars().editing.borrow_mut();
            let Some((draft, editing)) = draft.as_ref().zip(editing.as_mut()) else {
                return;
            };
            if keeps {
                editing.keep_mine(draft);
            } else {
                editing.give_up(draft);
            }
        }
        self.ivars().problem.replace(None);
        self.keep();
        self.show();
        self.save_soon();
    }

    pub(crate) fn can(&self, command: DraftCommand) -> bool {
        match command {
            DraftCommand::Send => self.may_send() && !self.ivars().is_busy.get(),
            DraftCommand::Attach => {
                self.may_attach() && (self.ivars().draft.borrow().as_ref()).is_some_and(|draft| draft.takes_files)
            }
            DraftCommand::Discard => self.may_discard(),
        }
    }

    pub(crate) fn perform(&self, command: DraftCommand) {
        match command {
            DraftCommand::Send => self.send(),
            DraftCommand::Attach => self.pick_files(),
            DraftCommand::Discard => self.ask_to_discard(),
        }
    }
}

/// Whether the draft in `view`, a tab of [`crate::open_draft`], can do `command` now.
pub fn can(view: &NSView, command: DraftCommand) -> bool {
    view.downcast_ref::<DraftView>().is_some_and(|draft| draft.can(command))
}

/// Does `command` with the draft in `view`.
pub fn perform(view: &NSView, command: DraftCommand) {
    if let Some(draft) = view.downcast_ref::<DraftView>() {
        draft.perform(command);
    }
}
