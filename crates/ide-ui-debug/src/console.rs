//! The debug console as a tab of its own (E60, E94): what the program and the adapter write, and a field that
//! evaluates an expression in the paused frame. Once its session ended, or after a restart, it shows its history only
//! and says so (Review C18).

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;

use ide_dap::persisted::{ConsoleKind, ConsoleLine};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, sel};
use objc2_app_kit::{
    NSAccessibility, NSBox, NSColor, NSScrollView, NSStackView, NSTextField, NSTextStorage, NSTextView,
    NSUserInterfaceLayoutOrientation, NSView,
};
use objc2_foundation::{NSAttributedString, NSDictionary, NSRange, NSSize, NSString};
use splat_i18n::{t, tf};

use super::model::console::Console;
use super::panel::DebugPanel;
use ide_ui_common::constant;
use ide_ui_common::util::{label, ns, pin_sides, set_action, with_editing};
use ide_ui_common::workspace_host::{TabId, TabKind, Tabs, Workspace};
#[cfg(feature = "selftest")]
mod selftest_probe;

pub(crate) struct ConsoleTab {
    /// The tab's document number; none when its window had closed.
    pub(crate) tab: Option<TabId>,
    /// The session it belongs to; none once it came back after a restart.
    pub(crate) session: Cell<Option<u64>>,
    pub(crate) title: RefCell<String>,
    model: RefCell<Console>,
    shown: RefCell<Shown>,
    text: Retained<NSTextView>,
    input: Retained<NSTextField>,
    input_frame: Retained<NSBox>,
    finished: Retained<NSTextField>,
    /// How far ↑ went back through what was asked.
    back: Cell<Option<usize>>,
    /// Output came that the view does not show yet.
    due: Cell<bool>,
    /// Counts the completions asked for, so only the answer to the last one is used.
    pub(crate) completing: Cell<u64>,
    /// The completions the menu below the field offers, with the text and caret they were asked for.
    pub(crate) offered: RefCell<Option<crate::values::Offered>>,
}

impl ConsoleTab {
    /// Opens a console tab for the session `session` named `title`, beside nothing, in `controller`'s window.
    pub(crate) fn open(panel: &DebugPanel, controller: &Workspace, session: u64, title: &str) -> Rc<ConsoleTab> {
        let console = ConsoleTab::build(panel, controller, title, Console::default());
        console.session.set(Some(session));
        console
    }

    /// Opens the finished console `title` with `history`, as a restart brings it back; no session starts.
    pub(crate) fn reopen(
        panel: &DebugPanel,
        controller: &Workspace,
        title: &str,
        history: Vec<ConsoleLine>,
    ) -> Rc<ConsoleTab> {
        ConsoleTab::build(panel, controller, title, Console::finished(history))
    }

    fn build(panel: &DebugPanel, controller: &Workspace, title: &str, model: Console) -> Rc<ConsoleTab> {
        let mtm = controller.mtm();
        let (root, text, (input, input_frame), finished) = views(mtm, panel);
        let tab = controller.add_tab(TabKind::Console, None, &tf("Debug-Konsole: {}", &[title]), root);
        input.setTag(tab.map_or(-1, TabId::tag));
        let console = Rc::new(ConsoleTab {
            tab,
            session: Cell::new(None),
            title: RefCell::new(title.to_string()),
            model: RefCell::new(model),
            shown: RefCell::default(),
            text,
            input,
            input_frame,
            finished,
            back: Cell::new(None),
            due: Cell::new(false),
            completing: Cell::new(0),
            offered: RefCell::new(None),
        });
        console.show_all();
        console
    }

    /// The field an expression is typed into.
    pub(crate) fn input(&self) -> &NSTextField {
        &self.input
    }

    pub(crate) fn lines(&self) -> Vec<ConsoleLine> {
        self.model.borrow().lines().to_vec()
    }

    pub(crate) fn is_finished(&self) -> bool {
        self.model.borrow().finished
    }

    /// Adds `text` of `kind` and shows it.
    pub(crate) fn push(self: &Rc<Self>, kind: ConsoleKind, text: &str) {
        self.model.borrow_mut().push(kind, text);
        self.show_soon();
    }

    /// Adds a message of the debug adapter, on lines apart from the program's output.
    pub(crate) fn push_message(self: &Rc<Self>, text: &str) {
        self.model.borrow_mut().push_message(text);
        self.show_soon();
    }

    /// Shows what came once the main thread took in all that is waiting, so a program that writes fast is drawn once
    /// per frame rather than per line.
    fn show_soon(self: &Rc<Self>) {
        if self.due.replace(true) {
            return;
        }
        let console = Rc::downgrade(self);
        ide_ui_common::util::after_frame(move || {
            if let Some(console) = console.upgrade() {
                console.show_all();
            }
        });
    }

    /// Takes the expression the user typed; `None` when there is nothing to evaluate.
    pub(crate) fn ask(&self, expression: &str) -> Option<String> {
        let asked = self.model.borrow_mut().ask(expression)?;
        self.back.set(None);
        self.input.setStringValue(&ns(""));
        self.show_all();
        Some(asked)
    }

    /// Ends the console with `note`: it takes no more input and says it is over.
    pub(crate) fn finish(&self, note: &str) {
        self.model.borrow_mut().finish(note);
        self.session.set(None);
        self.show_all();
    }

    /// Empties a finished console for a new session named `title`, which writes to it from now on.
    pub(crate) fn start_over(&self, controller: &Workspace, title: &str) {
        *self.model.borrow_mut() = Console::default();
        *self.title.borrow_mut() = title.to_string();
        self.session.set(None);
        if let Some(tab) = self.tab {
            controller.set_tab_title(tab, &tf("Debug-Konsole: {}", &[title]));
        }
        self.show_all();
    }

    /// Puts what was asked one step further back (↑) or forward (↓) into the field.
    pub(crate) fn step_history(&self, older: bool) {
        let back = history_step(self.back.get(), older);
        let text = match back {
            Some(back) => match self.model.borrow().asked(back) {
                Some(text) => text.to_string(),
                None => return,
            },
            None => String::new(),
        };
        self.back.set(back);
        self.input.setStringValue(&ns(&text));
    }

    /// Shows the whole history and, once it is over, the note instead of the field.
    fn show_all(&self) {
        self.due.set(false);
        let model = self.model.borrow();
        // SAFETY: The view keeps its text storage alive; asking for it keeps a TextKit 2 view on TextKit 2.
        let Some(storage) = (unsafe { self.text.textStorage() }) else {
            return;
        };
        with_editing(&storage, || self.shown.borrow_mut().update(&storage, &model));
        let end = storage.length();
        self.text.scrollRangeToVisible(NSRange::new(end, 0));
        self.input_frame.setHidden(model.finished);
        self.finished.setHidden(!model.finished);
        self.text.setAccessibilityLabel(Some(&ns(&if model.finished {
            tf("Debug-Konsole: {}, beendet", &[&self.title.borrow()])
        } else {
            tf("Debug-Konsole: {}", &[&self.title.borrow()])
        })));
    }
}

/// What the history view holds of a console: the length of each line as drawn, in UTF-16 code units, and how many
/// of the console's oldest lines had gone when it was drawn.
#[derive(Default)]
struct Shown {
    lengths: VecDeque<usize>,
    dropped: usize,
}

impl Shown {
    /// Brings `storage` in line with `console`, drawing again only the lines that went and the last one drawn: a
    /// console loses lines only at the front, and output continues only its last line.
    fn update(&mut self, storage: &NSTextStorage, console: &Console) {
        let lines = console.lines();
        let kept = still_drawn(self.lengths.len(), self.dropped, console.dropped(), lines.len());
        self.dropped = console.dropped();
        let Some(kept) = kept else {
            storage.setAttributedString(&NSAttributedString::new());
            self.lengths.clear();
            return self.append(storage, lines);
        };
        let empty = NSAttributedString::new();
        let last = self.lengths.pop_back().unwrap_or(0);
        let at = storage.length().saturating_sub(last);
        storage.replaceCharactersInRange_withAttributedString(NSRange::new(at, storage.length() - at), &empty);
        let gone = self.lengths.len() + 1 - kept;
        let front: usize = self.lengths.drain(..gone).sum();
        storage.replaceCharactersInRange_withAttributedString(NSRange::new(0, front.min(storage.length())), &empty);
        self.append(storage, &lines[kept - 1..]);
    }

    fn append(&mut self, storage: &NSTextStorage, lines: &[ConsoleLine]) {
        for line in lines {
            let drawn = styled(&line_text(line), line.kind);
            self.lengths.push_back(drawn.length());
            storage.appendAttributedString(&drawn);
        }
    }
}

/// How far back in what was asked ↑ (`older`) or ↓ goes from `back`, `None` being the empty field below the newest.
fn history_step(back: Option<usize>, older: bool) -> Option<usize> {
    match (back, older) {
        (None, true) => Some(0),
        (None, false) => None,
        (Some(back), true) => Some(back + 1),
        (Some(0), false) => None,
        (Some(back), false) => Some(back - 1),
    }
}

/// How many of the `drawn` lines, drawn when the console had dropped `dropped_then` lines, are still among its
/// `lines` now that it dropped `dropped_now`; `None` when it must be drawn anew.
fn still_drawn(drawn: usize, dropped_then: usize, dropped_now: usize, lines: usize) -> Option<usize> {
    dropped_now
        .checked_sub(dropped_then)
        .and_then(|gone| drawn.checked_sub(gone))
        .filter(|kept| (1..=lines).contains(kept))
}

/// The text the history shows for `line`, ending in a line break.
fn line_text(line: &ConsoleLine) -> String {
    let mut text = match line.kind {
        ConsoleKind::Input => format!("› {}", line.text),
        _ => line.text.clone(),
    };
    if !text.ends_with('\n') {
        text.push('\n');
    }
    text
}

/// A line of the console in the colour of its kind.
fn styled(text: &str, kind: ConsoleKind) -> Retained<NSAttributedString> {
    let color = match kind {
        ConsoleKind::Input | ConsoleKind::Output => NSColor::labelColor(),
        ConsoleKind::Result => NSColor::secondaryLabelColor(),
        ConsoleKind::Error => NSColor::systemRedColor(),
        ConsoleKind::Note => NSColor::tertiaryLabelColor(),
    };
    let font = ide_ui_common::style::mono(12.0);
    let keys = [
        constant!(objc2_app_kit::NSFontAttributeName),
        constant!(objc2_app_kit::NSForegroundColorAttributeName),
    ];
    let values: [&AnyObject; 2] = [&font, &color];
    let attributes = NSDictionary::<NSString, AnyObject>::from_slices(&keys, &values);
    // SAFETY: The attributes map the font and colour keys to a font and a colour.
    unsafe { NSAttributedString::initWithString_attributes(NSAttributedString::alloc(), &ns(text), Some(&attributes)) }
}

/// The field for an expression and the box it is drawn in.
type Input = (Retained<NSTextField>, Retained<NSBox>);

/// The console's views: the history, the field below it, and the note that takes the field's place once it is over.
fn views(
    mtm: MainThreadMarker,
    panel: &DebugPanel,
) -> (Retained<NSView>, Retained<NSTextView>, Input, Retained<NSTextField>) {
    let frame = ide_ui_common::style::START_FRAME;
    let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), frame);
    scroll.setHasVerticalScroller(true);
    scroll.setAutohidesScrollers(true);
    let text = NSTextView::initWithFrame(NSTextView::alloc(mtm), frame);
    text.setEditable(false);
    text.setSelectable(true);
    text.setRichText(false);
    text.setTextContainerInset(NSSize::new(8.0, 8.0));
    text.setAutoresizingMask(objc2_app_kit::NSAutoresizingMaskOptions::ViewWidthSizable);
    scroll.setDocumentView(Some(&text));
    let input = NSTextField::new(mtm);
    input.setPlaceholderString(Some(&ns(t("Ausdruck im angehaltenen Frame auswerten"))));
    input.setAccessibilityLabel(Some(&ns(t("Ausdruck auswerten"))));
    input.setFont(Some(&ide_ui_common::style::mono(12.0)));
    set_action(&input, panel, sel!(ideDebugEvaluate:));
    // SAFETY: The field holds its delegate weakly; the panel registry keeps the panel alive.
    unsafe { input.setDelegate(Some(ProtocolObject::from_ref(panel))) };
    let finished = label(mtm, t("Beendet: nur der Verlauf, ohne laufende Sitzung."));
    finished.setTextColor(Some(&NSColor::secondaryLabelColor()));
    finished.setFont(Some(&ide_ui_common::style::small_system()));
    let stack = NSStackView::new(mtm);
    stack.setOrientation(NSUserInterfaceLayoutOrientation::Vertical);
    stack.setSpacing(ide_ui_common::style::space::S);
    stack.setEdgeInsets(objc2_foundation::NSEdgeInsets {
        top: 0.0,
        left: 0.0,
        bottom: 8.0,
        right: 0.0,
    });
    stack.addArrangedSubview(&scroll);
    let input_frame = ide_ui_common::util::framed_field(&input, 5.0);
    for below in [&*input_frame as &NSView, &finished] {
        stack.addArrangedSubview(below);
        pin_sides(below, &stack, 8.0);
    }
    pin_sides(&scroll, &stack, 0.0);
    scroll.setContentHuggingPriority_forOrientation(1.0, objc2_app_kit::NSLayoutConstraintOrientation::Vertical);
    (stack.into_super(), text, (input, input_frame), finished)
}

impl DebugPanel {
    /// The console of the tab `tab`.
    pub(crate) fn console_of_tab(&self, tab: TabId) -> Option<Rc<ConsoleTab>> {
        self.ivars()
            .links
            .borrow()
            .consoles
            .iter()
            .find(|c| c.tab == Some(tab))
            .cloned()
    }

    /// The console of the session `session`.
    pub(crate) fn console_of(&self, session: u64) -> Option<Rc<ConsoleTab>> {
        self.ivars()
            .links
            .borrow()
            .consoles
            .iter()
            .find(|c| c.session.get() == Some(session))
            .cloned()
    }

    /// The tab of a console closed.
    pub(crate) fn console_closed(&self, tab: TabId) {
        self.ivars().links.borrow_mut().consoles.retain(|c| c.tab != Some(tab));
    }

    /// Opens the finished console `title` with `history`, as the layout brings it back.
    pub(crate) fn reopen_console(&self, title: &str, history: Vec<ConsoleLine>) -> bool {
        let Some(controller) = self.controller() else {
            return false;
        };
        let console = ConsoleTab::reopen(self, &controller, title, history);
        self.ivars().links.borrow_mut().consoles.push(console);
        true
    }

    /// The expression typed into the console of the tab the field belongs to, evaluated in the paused frame.
    pub(super) fn console_typed(&self, sender: Option<&AnyObject>) {
        let Some(field) = sender.and_then(|s| s.downcast_ref::<NSTextField>()) else {
            return;
        };
        let Some(console) = TabId::from_tag(field.tag()).and_then(|tab| self.console_of_tab(tab)) else {
            return;
        };
        let text = field.stringValue().to_string();
        let Some(expression) = console.ask(&text) else { return };
        let Some(session) = console.session.get() else { return };
        self.evaluate_in_console(session, &expression);
    }

    /// The console whose field is `field`.
    pub(crate) fn console_of_field(&self, field: &NSTextField) -> Option<Rc<ConsoleTab>> {
        TabId::from_tag(field.tag())
            .and_then(|tab| self.console_of_tab(tab))
            .filter(|c| std::ptr::eq(&*c.input, field))
    }

    /// ↑ and ↓ in a console's field go through what was asked.
    pub(super) fn console_key(&self, field: &NSTextField, older: bool) -> bool {
        match TabId::from_tag(field.tag())
            .and_then(|tab| self.console_of_tab(tab))
            .filter(|c| std::ptr::eq(&*c.input, field))
        {
            Some(console) => {
                console.step_history(older);
                true
            }
            None => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_walks_back_through_what_was_asked_and_down_returns_to_the_empty_field() {
        let mut back = None;
        let mut seen = Vec::new();
        for older in [true, true, true, false, false, false, false] {
            back = history_step(back, older);
            seen.push(back);
        }
        assert_eq!(seen, [Some(0), Some(1), Some(2), Some(1), Some(0), None, None]);
    }

    #[test]
    fn down_from_the_empty_field_stays_there() {
        assert_eq!(history_step(None, false), None);
        assert_eq!(history_step(Some(0), false), None);
    }

    #[test]
    fn a_console_that_dropped_nothing_redraws_only_its_last_line() {
        assert_eq!(still_drawn(3, 0, 0, 3), Some(3));
        assert_eq!(still_drawn(3, 0, 0, 5), Some(3));
    }

    #[test]
    fn lines_the_console_dropped_at_the_front_leave_the_drawing_too() {
        assert_eq!(still_drawn(5, 2, 4, 6), Some(3));
        assert_eq!(still_drawn(5, 0, 4, 2), Some(1));
    }

    #[test]
    fn a_console_drawn_anew_when_nothing_drawn_is_left() {
        assert_eq!(still_drawn(0, 0, 0, 2), None);
        assert_eq!(still_drawn(3, 0, 3, 4), None);
        assert_eq!(still_drawn(3, 0, 5, 4), None);
        assert_eq!(still_drawn(3, 4, 2, 4), None);
        assert_eq!(still_drawn(3, 0, 0, 2), None);
    }

    #[test]
    fn what_the_user_asked_is_marked_and_every_line_ends_in_a_break() {
        let line = |kind, text: &str| ConsoleLine {
            kind,
            text: text.into(),
        };
        assert_eq!(line_text(&line(ConsoleKind::Input, "x + 1")), "› x + 1\n");
        assert_eq!(line_text(&line(ConsoleKind::Result, "2")), "2\n");
        assert_eq!(line_text(&line(ConsoleKind::Output, "done\n")), "done\n");
        assert_eq!(line_text(&line(ConsoleKind::Error, "")), "\n");
        assert_eq!(line_text(&line(ConsoleKind::Note, "a\nb")), "a\nb\n");
    }
}
