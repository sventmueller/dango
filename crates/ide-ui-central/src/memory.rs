//! The sheet with what the central agent remembers: the instructions only the user writes, its notes with the proposed
//! ones first, and a search of everything that was said. Every change goes to the server at once.

mod export;
#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;
mod views;

use std::cell::{Cell, OnceCell, RefCell};

use block2::RcBlock;
use ide_central::model::memory::Piece;
use ide_central::wire::{Call, Entries, Memory, Version, Versions};
use ide_core::explain::Explained;
use ide_ui_common::alert::confirm_delete;
use ide_ui_common::build::{self, place_of};
use ide_ui_common::panel::announce;
use ide_ui_common::util::{Observation, activate, auto_layout, guarded, ns, observe, pin_edges, set_action, set_label};
use ide_ui_settings::form;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSButton, NSModalResponse, NSSearchField, NSSegmentSwitchTracking, NSSegmentedControl, NSTextView, NSView,
    NSWindow, NSWorkspace,
};
use objc2_foundation::{NSArray, NSObjectProtocol, NSString, NSURL};
use splat_i18n::{t, tf};

use crate::host::ask;
pub(crate) use views::{scrolled, text_view};

/// The height of the part that scrolls, which stays as the search narrows the list.
const HEIGHT: f64 = 440.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Part {
    #[default]
    Notes,
    History,
}

#[derive(Default)]
struct Shown {
    part: Part,
    search: String,
    memory: Option<Memory>,
    found: Option<Entries>,
    /// What the user changes now.
    edits: Option<Piece>,
    /// What said something else before, with that.
    earlier: Option<(Piece, Vec<Version>)>,
    problem: Option<String>,
}

pub(crate) struct Ui {
    window: Retained<NSWindow>,
    parts: Retained<NSSegmentedControl>,
    search: Retained<NSSearchField>,
    body: Retained<NSView>,
    export: Retained<NSButton>,
}

#[derive(Default)]
pub(crate) struct Ivars {
    shown: RefCell<Shown>,
    ui: OnceCell<Ui>,
    /// Holds the text the user changes.
    editor: RefCell<Option<Retained<NSTextView>>>,
    /// Counts the searches, so an answer to one before the last shows nothing.
    asked: Cell<u64>,
    is_busy: Cell<bool>,
    changes: OnceCell<Observation>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `MemorySheet` does not implement Drop.
    /// The sheet's controls, which answer their own actions; the block of the sheet keeps it.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDECentralMemory"]
    #[ivars = Ivars]
    pub(crate) struct MemorySheet;

    unsafe impl NSObjectProtocol for MemorySheet {}

    impl MemorySheet {
        #[unsafe(method(ideMemoryPart:))]
        fn part_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                let place = self.ivars().ui.get().map_or(0, |ui| ui.parts.selectedSegment());
                self.turn(if place == 1 { Part::History } else { Part::Notes });
            });
        }

        #[unsafe(method(ideMemorySearch:))]
        fn search_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(ui) = self.ivars().ui.get() {
                    self.look_for(ui.search.stringValue().to_string());
                }
            });
        }

        #[unsafe(method(ideMemoryEditInstructions:))]
        fn edit_instructions_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.edit(Some(Piece::Instructions)));
        }

        #[unsafe(method(ideMemoryNew:))]
        fn new_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.edit(Some(Piece::New)));
        }

        #[unsafe(method(ideMemoryEdit:))]
        fn edit_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(note) = self.note(sender) {
                    self.edit(Some(Piece::Note(note)));
                }
            });
        }

        #[unsafe(method(ideMemoryGiveUp:))]
        fn give_up_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.edit(None));
        }

        #[unsafe(method(ideMemorySave:))]
        fn save_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.save());
        }

        #[unsafe(method(ideMemoryAccept:))]
        fn accept_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(note) = self.note(sender) {
                    self.change(Call::AcceptNote { note });
                }
            });
        }

        #[unsafe(method(ideMemoryDelete:))]
        fn delete_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(note) = self.note(sender) {
                    self.delete(note);
                }
            });
        }

        #[unsafe(method(ideMemoryEarlierInstructions:))]
        fn earlier_instructions_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.turn_earlier(Piece::Instructions));
        }

        #[unsafe(method(ideMemoryEarlier:))]
        fn earlier_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(note) = self.note(sender) {
                    self.turn_earlier(Piece::Note(note));
                }
            });
        }

        #[unsafe(method(ideMemoryRestore:))]
        fn restore_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let version = place_of(sender).and_then(|place| {
                    let shown = self.ivars().shown.borrow();
                    let (piece, versions) = shown.earlier.as_ref()?;
                    Some((piece.clone(), versions.get(place)?.text.clone()))
                });
                if let Some((piece, text)) = version {
                    self.write(&piece, text);
                }
            });
        }

        #[unsafe(method(ideMemoryExport:))]
        fn export_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(folder) = export::pick(self.mtm()) {
                    self.export(folder);
                }
            });
        }

        #[unsafe(method(ideMemoryDone:))]
        fn done_action(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.close());
        }
    }
);

/// Shows the sheet on `parent`, unless that has one already.
pub(crate) fn show(parent: &NSWindow) {
    if parent.attachedSheet().is_some() {
        return;
    }
    let mtm = parent.mtm();
    let sheet = MemorySheet::new(mtm);
    let Some(ui) = sheet.ivars().ui.get() else { return };
    let window = ui.window.clone();
    sheet.read();
    let kept = RcBlock::new(move |_: NSModalResponse| {
        guarded((), || {
            let _ = &sheet;
        });
    });
    parent.beginSheet_completionHandler(&window, Some(&kept));
}

impl MemorySheet {
    fn new(mtm: MainThreadMarker) -> Retained<MemorySheet> {
        let this = Self::alloc(mtm).set_ivars(Ivars::default());
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let this: Retained<MemorySheet> = unsafe { msg_send![super(this), init] };
        let _ = this.ivars().ui.set(this.build(mtm));
        let me = Weak::from(&*this);
        let name = NSString::from_str(crate::MEMORY_CHANGED);
        let _ = this.ivars().changes.set(observe(mtm, &name, None, move |_| {
            if let Some(me) = me.load() {
                me.read();
            }
        }));
        this.draw();
        this
    }

    fn build(&self, mtm: MainThreadMarker) -> Ui {
        let names = [t("Notizen"), t("Verlauf")].map(ns);
        // SAFETY: Without a target and an action the control sends nothing; both are set below.
        let parts = unsafe {
            NSSegmentedControl::segmentedControlWithLabels_trackingMode_target_action(
                &NSArray::from_retained_slice(&names),
                NSSegmentSwitchTracking::SelectOne,
                None,
                None,
                mtm,
            )
        };
        parts.setSelectedSegment(0);
        set_action(&parts, self, sel!(ideMemoryPart:));
        set_label(&parts, Some(t("Notizen oder Verlauf")));
        let search = NSSearchField::new(mtm);
        set_action(&search, self, sel!(ideMemorySearch:));
        build::fixed_width(&search, 220.0);
        let head = build::row(mtm, 8.0, &[&parts, &build::spacer(mtm), &search]);
        let body = ide_ui_common::util::flipped(mtm);
        build::fixed_width(&body, form::WIDTH);
        let done = build::push_button(mtm, t("Fertig"), self, sel!(ideMemoryDone:));
        done.setKeyEquivalent(&ns("\r"));
        let export = build::push_button(mtm, t("Exportieren …"), self, sel!(ideMemoryExport:));
        let page = form::page(mtm, &body);
        let framed = crate::sheet::framed(mtm, &page, (HEIGHT, true), &[&export], &[&done]);
        let content = NSView::new(mtm);
        content.addSubview(&head);
        content.addSubview(&framed);
        auto_layout(&[&head, &framed]);
        let edge = form::MARGIN;
        activate([
            head.topAnchor()
                .constraintEqualToAnchor_constant(&content.topAnchor(), 16.0),
            head.leadingAnchor()
                .constraintEqualToAnchor_constant(&content.leadingAnchor(), edge),
            head.trailingAnchor()
                .constraintEqualToAnchor_constant(&content.trailingAnchor(), -edge),
            framed.topAnchor().constraintEqualToAnchor(&head.bottomAnchor()),
            framed.leadingAnchor().constraintEqualToAnchor(&content.leadingAnchor()),
            framed
                .trailingAnchor()
                .constraintEqualToAnchor(&content.trailingAnchor()),
            framed.bottomAnchor().constraintEqualToAnchor(&content.bottomAnchor()),
        ]);
        ide_ui_common::scale::follow(&content);
        let window = form::sheet::window(mtm);
        window.setTitle(&ns(t("Gedächtnis")));
        window.setContentView(Some(&content));
        window.setInitialFirstResponder(Some(&search));
        Ui {
            window,
            parts,
            search,
            body,
            export,
        }
    }

    fn close(&self) {
        if let Some(ui) = self.ivars().ui.get() {
            form::sheet::end(&ui.window);
        }
    }

    /// The id of the note whose button `sender` is.
    fn note(&self, sender: Option<&AnyObject>) -> Option<String> {
        let shown = self.ivars().shown.borrow();
        let note = shown.memory.as_ref()?.notes.get(place_of(sender)?)?;
        Some(note.id.clone())
    }

    fn set(&self, change: impl FnOnce(&mut Shown)) {
        change(&mut self.ivars().shown.borrow_mut());
        self.draw();
    }

    fn turn(&self, part: Part) {
        self.set(|shown| {
            shown.part = part;
            shown.found = None;
            shown.problem = None;
        });
        self.read();
    }

    fn look_for(&self, search: String) {
        if self.ivars().shown.borrow().search != search {
            self.ivars().shown.borrow_mut().search = search;
            self.read();
        }
    }

    /// Reads what the chosen part shows for the search now.
    fn read(&self) {
        let asked = self.ivars().asked.get() + 1;
        self.ivars().asked.set(asked);
        let (part, search) = {
            let shown = self.ivars().shown.borrow();
            (shown.part, shown.search.trim().to_owned())
        };
        match part {
            Part::Notes => self.ask(Call::Memory { search }, Some(asked), Shown::take),
            Part::History if search.is_empty() => self.set(|shown| shown.found = None),
            Part::History => self.ask(Call::SearchTalk { text: search }, Some(asked), |shown, found| {
                shown.found = Some(found);
            }),
        }
    }

    /// Asks `call` and has `put` take its answer, unless it is the answer to the search `asked` and another came since.
    fn ask<T: serde::de::DeserializeOwned + 'static>(
        &self,
        call: Call,
        asked: Option<u64>,
        put: impl FnOnce(&mut Shown, T) + 'static,
    ) {
        let me = Weak::from(self);
        ask(call, move |answer: Result<T, Explained>| {
            let Some(me) = me.load() else { return };
            if asked.is_some_and(|asked| asked != me.ivars().asked.get()) {
                return;
            }
            match answer {
                Ok(answer) => me.set(|shown| {
                    put(shown, answer);
                    shown.problem = None;
                }),
                Err(why) => me.fail(why.0),
            }
        });
    }

    fn fail(&self, why: String) {
        announce(self.mtm(), &why);
        self.set(|shown| shown.problem = Some(why));
    }

    /// Changes what is remembered and reads the list anew, which the search may narrow.
    fn change(&self, call: Call) {
        if self.ivars().is_busy.replace(true) {
            return;
        }
        let me = Weak::from(self);
        ask(call, move |answer: Result<Memory, Explained>| {
            let Some(me) = me.load() else { return };
            me.ivars().is_busy.set(false);
            match answer {
                Ok(_) => {
                    me.ivars().editor.replace(None);
                    me.set(|shown| {
                        shown.edits = None;
                        shown.earlier = None;
                        shown.problem = None;
                    });
                    me.read();
                }
                Err(why) => me.fail(why.0),
            }
        });
    }

    fn edit(&self, piece: Option<Piece>) {
        self.ivars().editor.replace(None);
        self.set(|shown| {
            shown.edits = piece;
            shown.earlier = None;
            shown.problem = None;
        });
        let editor = self.ivars().editor.borrow().clone();
        if let Some(window) = editor.as_ref().and_then(|editor| editor.window()) {
            window.makeFirstResponder(editor.as_deref().map(|editor| editor as &objc2_app_kit::NSResponder));
        }
    }

    fn save(&self) {
        let piece = self.ivars().shown.borrow().edits.clone();
        let text = (self.ivars().editor.borrow().as_ref()).map(|editor| editor.string().to_string());
        if let (Some(piece), Some(text)) = (piece, text) {
            self.write(&piece, text);
        }
    }

    fn write(&self, piece: &Piece, text: String) {
        self.change(match piece {
            Piece::Instructions => Call::SetInstructions { text },
            Piece::Note(note) => Call::SaveNote {
                note: Some(note.clone()),
                text,
            },
            Piece::New => Call::SaveNote { note: None, text },
        });
    }

    fn delete(&self, note: String) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let me = Weak::from(self);
        confirm_delete(
            &ui.window,
            t("Diese Notiz löschen?"),
            t("Sie wird mit ihren früheren Fassungen gelöscht. Das lässt sich nicht widerrufen."),
            t("Löschen"),
            move || {
                if let Some(me) = me.load() {
                    me.change(Call::DeleteNote { note });
                }
            },
        );
    }

    /// Shows what `piece` said before, or no longer.
    fn turn_earlier(&self, piece: Piece) {
        let is_open = (self.ivars().shown.borrow().earlier.as_ref()).is_some_and(|(open, _)| *open == piece);
        if is_open {
            return self.set(|shown| shown.earlier = None);
        }
        let note = match &piece {
            Piece::Note(note) => Some(note.clone()),
            Piece::Instructions | Piece::New => None,
        };
        self.ask(Call::EarlierVersions { note }, None, |shown, versions: Versions| {
            shown.earlier = Some((piece, versions.versions));
        });
    }

    fn export(&self, folder: std::path::PathBuf) {
        if let Some(ui) = self.ivars().ui.get() {
            ui.export.setEnabled(false);
        }
        let me = Weak::from(self);
        export::run(self.mtm(), folder, move |done| {
            let Some(me) = me.load() else { return };
            if let Some(ui) = me.ivars().ui.get() {
                ui.export.setEnabled(true);
            }
            match done {
                Ok(folder) => {
                    announce(me.mtm(), &tf("Exportiert nach {}", &[&folder.display().to_string()]));
                    let url = NSURL::fileURLWithPath(&ns(&folder.to_string_lossy()));
                    NSWorkspace::sharedWorkspace()
                        .activateFileViewerSelectingURLs(&NSArray::from_retained_slice(&[url]));
                }
                Err(why) => me.fail(why.0),
            }
        });
    }

    fn draw(&self) {
        let Some(ui) = self.ivars().ui.get() else { return };
        let shown = self.ivars().shown.borrow();
        let placeholder = match shown.part {
            Part::Notes => t("Notizen durchsuchen"),
            Part::History => t("Im Verlauf suchen"),
        };
        ui.search.setPlaceholderString(Some(&ns(placeholder)));
        set_label(&ui.search, Some(placeholder));
        let typed = (self.ivars().editor.borrow().as_ref()).map(|editor| {
            let is_focused = editor.window().and_then(|window| window.firstResponder());
            let is_focused = is_focused
                .is_some_and(|focused| std::ptr::eq(Retained::as_ptr(&focused).cast(), Retained::as_ptr(editor)));
            (editor.clone(), is_focused)
        });
        let views = views::of(self, &shown);
        for old in ui.body.subviews().iter() {
            old.removeFromSuperview();
        }
        let stack = form::stack(self.mtm(), &views);
        ide_ui_common::scale::follow(&stack);
        ui.body.addSubview(&stack);
        pin_edges(&stack, &ui.body);
        if let Some((editor, true)) = typed {
            ui.window.makeFirstResponder(Some(&editor));
        }
    }

    /// The text view of what the user changes, which begins with `text` and lasts until they are through.
    fn editor(&self, text: &str) -> Retained<NSTextView> {
        let mut editor = self.ivars().editor.borrow_mut();
        editor.get_or_insert_with(|| text_view(self.mtm(), text)).clone()
    }
}

impl Shown {
    fn take(&mut self, memory: Memory) {
        let holds = |piece: &Piece| match piece {
            Piece::Note(id) => memory.notes.iter().any(|note| note.id == *id),
            Piece::Instructions | Piece::New => true,
        };
        if self.earlier.as_ref().is_some_and(|(piece, _)| !holds(piece)) {
            self.earlier = None;
        }
        self.memory = Some(memory);
    }
}
