//! The Shortcuts tab: every command of the shortcut table with a button that shows its shortcut and takes the next one
//! pressed, one that clears it and one that brings the default back. A local event monitor takes the key presses while
//! a shortcut is awaited, since the menus would run them otherwise.

use std::cell::RefCell;
use std::ptr::NonNull;

use block2::RcBlock;
use dispatch2::MainThreadBound;
use ide_core::explain::Explained;
use ide_keymap::Keymap;
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSBezelStyle, NSButton, NSControlSize, NSEvent, NSEventMask, NSEventModifierFlags, NSLayoutAttribute, NSStackView,
    NSTextField, NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use ide_ui_common::paint;
use ide_ui_common::util::{guarded, main_soon, ns, set_action, set_label};

use crate::form::{self, Row};
use crate::model::shortcuts::{self, Changes, Command, Outcome};

/// The virtual key code of Escape, which ends the wait for a shortcut.
const ESCAPE: u16 = 0x35;
/// The least width of a shortcut's button, so the column reads as one.
const BUTTON: f64 = 130.0;
const SYMBOL: f64 = 12.0;

struct Shown {
    command: Command,
    button: Retained<NSButton>,
    clear: Retained<NSButton>,
    reset: Retained<NSButton>,
}

/// A row whose next key press becomes its shortcut.
struct Recording {
    row: usize,
    monitor: Retained<AnyObject>,
}

pub(crate) struct ShortcutsIvars {
    /// The rows in the page's order, which the buttons' tags count, once the tab was built.
    rows: RefCell<Vec<Shown>>,
    recording: RefCell<Option<Recording>>,
    /// The line under the row changed last that says why it was refused or who lost the shortcut.
    note: Retained<NSTextField>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `ShortcutsSettings` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEShortcutsSettings"]
    #[ivars = ShortcutsIvars]
    pub(crate) struct ShortcutsSettings;

    unsafe impl NSObjectProtocol for ShortcutsSettings {}

    impl ShortcutsSettings {
        #[unsafe(method(ideShortcutRecord:))]
        fn record_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(row) = row_of(sender) else { return };
                let again = self.ivars().recording.borrow().as_ref().is_some_and(|now| now.row == row);
                self.stop();
                self.ivars().note.setHidden(true);
                if !again {
                    self.record(row);
                }
                self.reload();
            });
        }

        #[unsafe(method(ideShortcutClear:))]
        fn clear_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.stop();
                if let Some((row, command)) = row_of(sender).and_then(|row| Some((row, self.command(row)?))) {
                    self.change(row, shortcuts::clear(command.id()), None);
                }
            });
        }

        #[unsafe(method(ideShortcutReset:))]
        fn reset_action(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                self.stop();
                if let Some((row, command)) = row_of(sender).and_then(|row| Some((row, self.command(row)?))) {
                    let host = crate::host::host();
                    self.follow(row, shortcuts::reset(&host.keymap(), command.id(), |chord| host.glyphs(chord)));
                }
            });
        }
    }
);

fn row_of(sender: Option<&AnyObject>) -> Option<usize> {
    usize::try_from(sender?.downcast_ref::<NSButton>()?.tag()).ok()
}

impl ShortcutsSettings {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<ShortcutsSettings> {
        let note = form::note_field(mtm, "", form::TEXT);
        note.setHidden(true);
        let this = Self::alloc(mtm).set_ivars(ShortcutsIvars {
            rows: RefCell::new(Vec::new()),
            recording: RefCell::new(None),
            note,
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        unsafe { msg_send![super(this), init] }
    }

    /// The tab, a section per group of commands.
    pub(crate) fn view(&self) -> Retained<NSView> {
        let mtm = self.mtm();
        let mut views = Vec::new();
        for group in shortcuts::groups() {
            let rows: Vec<Row> = group.commands().iter().map(|command| self.row(*command)).collect();
            views.push(form::heading(mtm, group.title()));
            views.push(form::grid(mtm, &rows));
        }
        self.reload();
        form::page(mtm, &form::stack(mtm, &views))
    }

    fn row(&self, command: Command) -> Row {
        let mtm = self.mtm();
        let mut rows = self.ivars().rows.borrow_mut();
        let tag = isize::try_from(rows.len()).unwrap_or(-1);
        // SAFETY: Without a target and an action the button sends nothing until `set_action` gives it both.
        let button = unsafe { NSButton::buttonWithTitle_target_action(&ns(""), None, None, mtm) };
        button.setBezelStyle(NSBezelStyle::Push);
        button.setControlSize(NSControlSize::Small);
        set_action(&button, self, sel!(ideShortcutRecord:));
        button.setTag(tag);
        button
            .widthAnchor()
            .constraintGreaterThanOrEqualToConstant(BUTTON)
            .setActive(true);
        let small = |symbol: &str, title: &str, action: Sel| {
            let small = ide_ui_common::ui_size::symbol_button(mtm, symbol, title, SYMBOL, Some(self), action);
            small.setTag(tag);
            set_label(&small, Some(&format!("{title}: {}", command.title())));
            small
        };
        let clear = small("xmark.circle", t("Kürzel entfernen"), sel!(ideShortcutClear:));
        let reset = small(
            "arrow.uturn.backward",
            t("Standardkürzel wiederherstellen"),
            sel!(ideShortcutReset:),
        );
        let line = NSStackView::new(mtm);
        line.setOrientation(NSUserInterfaceLayoutOrientation::Horizontal);
        line.setAlignment(NSLayoutAttribute::CenterY);
        line.setSpacing(ide_ui_common::style::space::S);
        // A hidden button keeps its room, so the shortcuts stand in one column.
        line.setDetachesHiddenViews(false);
        for view in [&button, &clear, &reset] {
            line.addArrangedSubview(view);
        }
        let row = Row::group(mtm, command.title(), &line, &button);
        rows.push(Shown {
            command,
            button,
            clear,
            reset,
        });
        row
    }

    fn command(&self, row: usize) -> Option<Command> {
        self.ivars().rows.borrow().get(row).map(|shown| shown.command)
    }

    /// Shows the table as it is now, which the sync or the user's own edit of the file may have changed.
    pub(crate) fn reload(&self) {
        let host = crate::host::host();
        let keymap = host.keymap();
        let awaited = self.ivars().recording.borrow().as_ref().map(|recording| recording.row);
        for (n, row) in self.ivars().rows.borrow().iter().enumerate() {
            let chord = keymap.key(row.command.id()).and_then(shortcuts::chord);
            let title = match &chord {
                _ if awaited == Some(n) => t("Kürzel drücken …").to_string(),
                Some(chord) => host.glyphs(chord),
                None => t("Kein Kürzel").to_string(),
            };
            row.button.setTitle(&ns(&title));
            set_label(&row.button, Some(&format!("{}: {title}", row.command.title())));
            row.clear.setHidden(chord.is_none());
            row.reset.setHidden(!is_changed(&keymap, row.command));
        }
    }

    /// Waits for the shortcut of row `row`: the next key press in this window is it.
    fn record(&self, row: usize) {
        let this = Weak::from(self);
        let block = RcBlock::new(move |event: NonNull<NSEvent>| -> *mut NSEvent {
            guarded(event.as_ptr(), || {
                // SAFETY: AppKit hands the monitor a live event for the duration of the call.
                let pressed = unsafe { event.as_ref() };
                let taken = this.load().is_some_and(|this| this.pressed(row, pressed));
                if taken { std::ptr::null_mut() } else { event.as_ptr() }
            })
        });
        // SAFETY: The block returns the event it was given, or none for a key press the page took.
        let monitor = unsafe { NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &block) };
        *self.ivars().recording.borrow_mut() = monitor.map(|monitor| Recording { row, monitor });
    }

    /// Takes the key press `event` for row `row`, if it went to this page; else the wait is over.
    fn pressed(&self, row: usize, event: &NSEvent) -> bool {
        let button = self.ivars().rows.borrow().get(row).map(|shown| shown.button.clone());
        let here = button.and_then(|button| button.window());
        let ours = matches!((here, event.window(self.mtm())), (Some(here), Some(window)) if here == window);
        let plain = !event
            .modifierFlags()
            .intersects(NSEventModifierFlags::Command | NSEventModifierFlags::Control | NSEventModifierFlags::Option);
        let host = crate::host::host();
        let chord = (ours && !(plain && event.keyCode() == ESCAPE))
            .then(|| host.chord_of(event))
            .flatten();
        // The monitor is removed only after its own call.
        let this = MainThreadBound::new(Weak::from(self), self.mtm());
        main_soon(move || {
            let Some(this) = MainThreadMarker::new().and_then(|mtm| this.get(mtm).load()) else {
                return;
            };
            this.stop();
            match (chord, this.command(row)) {
                (Some(chord), Some(command)) => {
                    let host = crate::host::host();
                    let outcome = shortcuts::press(&host.keymap(), command.id(), &chord, |chord| host.glyphs(chord));
                    this.follow(row, outcome);
                }
                _ => this.reload(),
            }
        });
        ours
    }

    fn stop(&self) {
        if let Some(recording) = self.ivars().recording.borrow_mut().take() {
            // SAFETY: The monitor is the object `addLocalMonitorForEventsMatchingMask_handler` returned, removed once.
            unsafe { NSEvent::removeMonitor(&recording.monitor) };
        }
    }

    fn follow(&self, row: usize, outcome: Outcome) {
        match outcome {
            Outcome::Refused(why) => {
                self.say(row, &why, true);
                self.reload();
            }
            Outcome::Changed { changes, note } => self.change(row, changes, note),
        }
    }

    /// Stores `changes`, which the menus take up at once, and says `note` under row `row`, or why it failed.
    fn change(&self, row: usize, changes: Changes, note: Option<String>) {
        match crate::host::host().change_shortcuts(&changes) {
            Ok(()) => self.say(row, note.as_deref().unwrap_or_default(), false),
            Err(Explained(why)) => self.say(row, &why, true),
        }
        self.reload();
    }

    fn say(&self, row: usize, text: &str, failed: bool) {
        let note = &self.ivars().note;
        note.setStringValue(&ns(text));
        let color = if failed { paint::red() } else { paint::text_muted() };
        note.setTextColor(Some(&color));
        note.setHidden(text.is_empty());
        if let Some(row) = self.ivars().rows.borrow().get(row) {
            form::place_under(&row.button, note);
        }
    }
}

fn is_changed(keymap: &Keymap, command: Command) -> bool {
    keymap.is_changed(command.id())
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use selftest_probe::*;
