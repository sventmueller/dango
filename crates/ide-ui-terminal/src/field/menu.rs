//! The completion menu of the input field (F93), as Warp opens it on ⌃Space, or on Tab while no suggestion shows:
//! the candidates for the word being typed with what each does, above the field where the word starts, or without
//! the field above the word at the shell's prompt, where taking one types it into the shell. Typing filters it, by scattered letters too; ↑ and ↓ or Tab
//! and ⇧Tab move, Return, → or a click take the selected one, Escape closes it. The selected one shows faint after the
//! text, as a suggestion does.

use std::cell::{Cell, RefCell};

use ide_suggest::{Candidate, Completion};
use objc2::rc::Retained;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAccessibility, NSColor, NSEvent, NSFont, NSLineBreakMode, NSTextField, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWorkspace,
};
use objc2_foundation::{NSObjectProtocol, NSPoint, NSRect, NSSize};

use super::suggest::{Completer, complete_enough, place_line};
use crate::TerminalView;
use ide_ui_common::util::{guarded, ns};

/// How long a Tab waits for the delayed stage before it completes with what the instant stage has.
const TAB_WAITS: std::time::Duration = ide_suggest::TIME_LIMIT;

/// How many candidates show at once.
const SHOWN: usize = 8;
const ROW_HEIGHT: f64 = 22.0;
/// The room around the rows and between a row's edge and its text.
const PADDING: f64 = 4.0;
const TEXT_X: f64 = 8.0;
/// The room between a candidate and what it does.
const GAP: f64 = 16.0;
const NAME_WIDEST: f64 = 280.0;
const ABOUT_WIDEST: f64 = 320.0;
const NARROWEST: f64 = 160.0;
/// The room between the menu and the field.
const ABOVE_FIELD: f64 = 4.0;

/// Which menu row a row view is.
pub(crate) struct RowIvars {
    view: u64,
    row: Cell<usize>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `MenuRow` does not implement Drop.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TermCompletionRow"]
    #[ivars = RowIvars]
    struct MenuRow;

    unsafe impl NSObjectProtocol for MenuRow {}

    impl MenuRow {
        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, _event: &NSEvent) {
            guarded((), || {
                if let Some(view) = crate::find(self.ivars().view) {
                    view.ivars().menu.choose_row(&view, self.ivars().row.get());
                }
            });
        }

        #[unsafe(method(accessibilityPerformPress))]
        fn accessibility_press(&self) -> bool {
            guarded(false, || {
                if let Some(view) = crate::find(self.ivars().view) {
                    view.ivars().menu.choose_row(&view, self.ivars().row.get());
                }
                true
            })
        }
    }
);

struct Row {
    view: Retained<MenuRow>,
    name: Retained<NSTextField>,
    about: Retained<NSTextField>,
}

/// The completion menu of a session view, while it is open, and the Tab that waits for the delayed stage.
#[derive(Default)]
pub(crate) struct CompletionMenu {
    open: RefCell<Option<Menu>>,
    /// The menu was closed while it was being laid out, which takes it away at its end.
    closing: Cell<bool>,
    /// The line a Tab waits for the delayed stage on, and whether it is the one at the shell's prompt.
    waiting_tab: RefCell<Option<(String, bool)>>,
}

/// How the menu came to open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Opening {
    /// The user asked for it.
    Asked,
    /// By itself while the user typed at the shell's prompt.
    WhileTyping,
}

/// Where the insertion point is in the line when a key reaches the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Caret {
    AtEnd,
    Inside,
}

/// The open menu of one field.
struct Menu {
    root: Retained<NSView>,
    background: Retained<NSVisualEffectView>,
    rows: Vec<Row>,
    /// It completes the line typed at the shell's prompt rather than the field's text.
    raw: bool,
    /// Where the word being completed starts in the line, in bytes.
    start: usize,
    /// Every candidate at that place, which the scattered letters choose from.
    every: Vec<Candidate>,
    /// What the menu lists, best first.
    found: Vec<Candidate>,
    /// The completion the candidates take the word's place with.
    completion: Completion,
    selected: usize,
    first: usize,
    /// It opened by itself while typing at the shell's prompt, so Return runs the line rather than choosing.
    auto: bool,
    /// The user moved the selection, so Tab takes the selected candidate rather than the suggestion.
    moved: bool,
}

fn row(mtm: MainThreadMarker, view: u64, index: usize, font: &NSFont) -> Row {
    let this = MenuRow::alloc(mtm).set_ivars(RowIvars {
        view,
        row: Cell::new(index),
    });
    // SAFETY: NSView's designated initializer, called once on the newly allocated object.
    let row_view: Retained<MenuRow> = unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] };
    row_view.setWantsLayer(true);
    if let Some(layer) = row_view.layer() {
        layer.setCornerRadius(5.0);
    }
    row_view.setAccessibilityElement(true);
    row_view.setAccessibilityRole(Some(ide_ui_terminal_render::constant!(
        objc2_app_kit::NSAccessibilityButtonRole
    )));
    let name = ide_ui_common::util::label(mtm, "");
    name.setFont(Some(font));
    name.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    let about = ide_ui_common::util::label(mtm, "");
    about.setFont(Some(&NSFont::systemFontOfSize(ide_ui_common::style::SMALL)));
    about.setLineBreakMode(NSLineBreakMode::ByTruncatingTail);
    for label in [&name, &about] {
        ide_ui_common::util::hide_from_voiceover(label);
        row_view.addSubview(label);
    }
    Row {
        view: row_view,
        name,
        about,
    }
}

impl Menu {
    /// Puts the `shown` candidates from the first on into the rows and marks the selected one; how wide the widest
    /// candidate and description are.
    fn fill(&self, shown: usize) -> (f64, f64) {
        let (mut name_width, mut about_width) = (0.0_f64, 0.0_f64);
        for (at, row) in self.rows.iter().enumerate() {
            let Some(candidate) = self.found.get(self.first + at).filter(|_| at < shown) else {
                row.view.setHidden(true);
                continue;
            };
            row.view.setHidden(false);
            row.view.ivars().row.set(at);
            row.name.setStringValue(&ns(&candidate.text));
            let about = candidate.description.as_deref().unwrap_or_default();
            row.about.setStringValue(&ns(about));
            row.view
                .setAccessibilityLabel(Some(&ns(&spoken(&candidate.text, about))));
            let selected = self.first + at == self.selected;
            row.view.setAccessibilitySelected(selected);
            let (name_colour, about_colour, ground) = if selected {
                (
                    NSColor::alternateSelectedControlTextColor(),
                    NSColor::alternateSelectedControlTextColor(),
                    NSColor::selectedContentBackgroundColor(),
                )
            } else {
                (
                    NSColor::labelColor(),
                    NSColor::secondaryLabelColor(),
                    NSColor::clearColor(),
                )
            };
            row.name.setTextColor(Some(&name_colour));
            row.about.setTextColor(Some(&about_colour));
            if let Some(layer) = row.view.layer() {
                layer.setBackgroundColor(Some(&ground.CGColor()));
            }
            for label in [&row.name, &row.about] {
                label.sizeToFit();
            }
            name_width = name_width.max(row.name.frame().size.width.min(NAME_WIDEST));
            about_width = about_width.max(row.about.frame().size.width.min(ABOUT_WIDEST));
        }
        (name_width, about_width)
    }

    /// Places the `shown` rows top down in a menu of `size`, each description at `about_x` and each candidate
    /// `name_width` wide.
    fn lay_out(&self, shown: usize, size: NSSize, about_x: f64, name_width: f64) {
        let inner = size.width - 2.0 * PADDING;
        for (at, row) in self.rows.iter().enumerate().take(shown) {
            let top = size.height - PADDING - (at + 1) as f64 * ROW_HEIGHT;
            row.view
                .setFrame(NSRect::new(NSPoint::new(PADDING, top), NSSize::new(inner, ROW_HEIGHT)));
            let place = |label: &NSTextField, x: f64, wide: f64| {
                let tall = label.intrinsicContentSize().height;
                label.setFrame(NSRect::new(
                    NSPoint::new(x, ((ROW_HEIGHT - tall) / 2.0).round()),
                    NSSize::new(wide.max(0.0), tall),
                ));
            };
            place(&row.name, TEXT_X, name_width);
            place(&row.about, about_x, inner - about_x - TEXT_X);
        }
    }
}

/// The candidates of `completion` first, then those of `every` the word matches by scattered letters, each once.
fn merge(completion: &Completion, every: &[Candidate]) -> Vec<Candidate> {
    let mut found = completion.candidates.clone();
    let titles: Vec<(&str, &str)> = every.iter().map(|candidate| (candidate.text.as_str(), "")).collect();
    for index in crate::palette::rank(&completion.word, &titles) {
        let candidate = &every[index];
        if !found.iter().any(|known| known.text == candidate.text) {
            found.push(candidate.clone());
        }
    }
    found
}

/// The longest start all of `names` share.
fn shared_start(names: &[&str]) -> String {
    let Some(first) = names.first() else {
        return String::new();
    };
    names.iter().fold(first.to_string(), |common, name| {
        common
            .chars()
            .zip(name.chars())
            .take_while(|(a, b)| a == b)
            .map(|(a, _)| a)
            .collect()
    })
}

/// What VoiceOver says for a row: the candidate and what it does, where it says.
fn spoken(text: &str, about: &str) -> String {
    [text, about]
        .iter()
        .filter(|part| !part.is_empty())
        .copied()
        .collect::<Vec<_>>()
        .join(", ")
}

/// The keys that make the line `old` read `new` at the shell's prompt: what `new` adds to the word from byte `start`
/// on, or as many deletes as the word has characters and then the new word.
fn typed_keys(old: &str, new: &str, start: usize) -> String {
    let old_word = old.get(start..).unwrap_or_default();
    let new_word = new.get(start..).unwrap_or_default();
    match new_word.strip_prefix(old_word) {
        Some(rest) => rest.to_string(),
        None => format!("{}{new_word}", "\x7f".repeat(old_word.chars().count())),
    }
}

/// `text` completed as far as the candidates of `completion` agree beyond the word typed, open after a folder or an
/// option's `=`; none where they agree on no more than the word.
fn widened(completion: &Completion, text: &str) -> Option<String> {
    let names: Vec<&str> = completion.candidates.iter().map(|c| c.text.as_str()).collect();
    let common = shared_start(&names);
    if common.chars().count() <= completion.word.chars().count() {
        return None;
    }
    let line = completion.apply(text, &common);
    Some(if common.ends_with(['/', '=']) {
        line
    } else {
        line.trim_end().to_string()
    })
}

/// What a key does to the open menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuKey {
    /// Moves the selection down, or up when false.
    Step(bool),
    Choose,
    Close,
}

/// What the key with virtual `code` does to the open menu, with `shift` held and the insertion point `at_end` of the
/// line; none where the menu leaves it alone.
fn menu_key(code: u16, shift: bool, at_end: bool) -> Option<MenuKey> {
    match code {
        125 => Some(MenuKey::Step(true)),
        126 => Some(MenuKey::Step(false)),
        48 => Some(MenuKey::Step(!shift)),
        36 | 76 => Some(MenuKey::Choose),
        124 if at_end => Some(MenuKey::Choose),
        53 => Some(MenuKey::Close),
        _ => None,
    }
}

/// The selection after a step `down` or up among `count` candidates, round at either end.
fn stepped(selected: usize, count: usize, down: bool) -> usize {
    let count = count.max(1);
    if down {
        (selected + 1) % count
    } else {
        (selected + count - 1) % count
    }
}

/// How many rows fit into `room` points, at least one.
fn rows_that_fit(room: f64) -> usize {
    (1..=SHOWN)
        .take_while(|rows| 2.0 * PADDING + *rows as f64 * ROW_HEIGHT <= room)
        .last()
        .unwrap_or(1)
}

/// The menu's frame in a view of `bounds` for `shown` rows whose widest candidate and description are `widths`
/// wide, beside `anchor` where the word starts: with `raw` above the prompt's word or below it where there is no room
/// above, else over the field. Also the gap between candidates and descriptions.
fn menu_frame(bounds: NSSize, anchor: Option<NSRect>, raw: bool, shown: usize, widths: (f64, f64)) -> (NSRect, f64) {
    let (name_width, about_width) = widths;
    let gap = if about_width > 0.0 { GAP } else { 0.0 };
    let width = (2.0 * (PADDING + TEXT_X) + name_width + gap + about_width)
        .max(NARROWEST)
        .min(bounds.width - 2.0 * PADDING);
    let height = 2.0 * PADDING + shown as f64 * ROW_HEIGHT;
    let left = anchor.map_or(PADDING, |rect| rect.origin.x - PADDING - TEXT_X);
    let x = left.min(bounds.width - width - PADDING).max(PADDING);
    let y = match anchor.filter(|_| raw) {
        Some(cell) if cell.origin.y - height - ABOVE_FIELD >= 0.0 => cell.origin.y - height - ABOVE_FIELD,
        Some(cell) => cell.origin.y + cell.size.height + ABOVE_FIELD,
        None => bounds.height - height - ABOVE_FIELD,
    };
    (NSRect::new(NSPoint::new(x, y), NSSize::new(width, height)), gap)
}

/// What shows faint after `text` for the line `preview` the selected candidate makes; none where it adds nothing.
fn ghost_rest<'a>(preview: Option<&'a str>, text: &str) -> Option<&'a str> {
    preview
        .and_then(|line| line.strip_prefix(text))
        .filter(|rest| !rest.is_empty())
}

impl CompletionMenu {
    /// Every candidate at the place of the word being typed in `text`, which scattered letters choose from: what the
    /// delayed stage found where it answered for this line, else what the instant stage has.
    fn every_for(view: &TerminalView, text: &str, completion: &Completion) -> Vec<Candidate> {
        match view.ivars().completer.later_for(text) {
            Some(later) => later.every,
            None => Completer::instant_completion(view, &place_line(text, completion)).candidates,
        }
    }

    /// The completion of `text` and every candidate at its word's place, as Tab takes them: the delayed stage's, or
    /// the instant stage's where it lacks no spec and no folder, or with `now` whatever it has.
    fn completion_now(view: &TerminalView, text: &str, now: bool) -> Option<(Completion, Vec<Candidate>)> {
        if let Some(later) = view.ivars().completer.later_for(text) {
            return Some((later.completion, later.every));
        }
        let completion = Completer::instant_completion(view, text);
        let every = Completer::instant_completion(view, &place_line(text, &completion));
        (now || complete_enough(&completion) && complete_enough(&every)).then_some((completion, every.candidates))
    }

    /// Tab came before the delayed stage answered for `text`, which it asks for: Tab completes once it answers, or
    /// with what the instant stage has after `TAB_WAITS`, as long as the line is still the same.
    fn tab_after_later(&self, view: &TerminalView, raw: bool, text: &str) {
        *self.waiting_tab.borrow_mut() = Some((text.to_string(), raw));
        view.ivars()
            .completer
            .ask_later(view, raw, text, super::suggest::Asking::Again);
        let line = text.to_string();
        let id = view.id();
        ide_ui_common::util::main_after(TAB_WAITS, move || {
            if let Some(view) = crate::find(id) {
                view.ivars().menu.run_waiting_tab(&view, &line, true);
            }
        });
    }

    /// Runs the Tab that waits for `line` once the delayed stage answered for it, or with `now` without it; one typed
    /// at the shell's prompt goes to the shell's own completion where the terminal finds nothing. A Tab is dropped once
    /// the line changed.
    pub(super) fn run_waiting_tab(&self, view: &TerminalView, line: &str, now: bool) {
        let Some((waited, raw)) = self.waiting_tab.borrow().clone() else {
            return;
        };
        if waited != line {
            return;
        }
        if Self::line(view, raw).as_deref() != Some(line) {
            self.waiting_tab.borrow_mut().take();
            return;
        }
        let Some((completion, every)) = Self::completion_now(view, line, now) else {
            return;
        };
        self.waiting_tab.borrow_mut().take();
        if self.complete_with(view, raw, line, &completion, &every) {
            if raw {
                view.ivars().raw.suggest(view);
            }
        } else if raw {
            view.with_session(|session| session.type_bytes(b"\t".to_vec()));
        } else {
            objc2_app_kit::NSBeep();
        }
    }

    /// The line the menu completes: the field's text, or with `raw` the line typed at the shell's prompt.
    fn line(view: &TerminalView, raw: bool) -> Option<String> {
        if raw {
            return view
                .with_session(|session| session.typed_line())
                .flatten()
                .map(|(typed, _)| typed.text);
        }
        view.ivars().field.input().map(super::InputField::text)
    }

    /// Makes `old` read `new`: in the field as its text, at the shell's prompt as typed keys, deleting the word from
    /// byte `start` on first where `new` does not just continue it.
    fn put(view: &TerminalView, raw: bool, old: &str, new: &str, start: usize) {
        if !raw {
            if let Some(field) = view.ivars().field.input() {
                field.set_text(new);
            }
            return;
        }
        let keys = typed_keys(old, new, start);
        view.with_session(|session| session.type_bytes(keys));
    }

    /// ⌃Space, or Tab while no suggestion shows: one candidate takes the word's place; several complete it as far as
    /// those starting with it agree and open the menu, which also lists those the word matches by scattered letters.
    /// With `raw` it completes the line typed at the shell's prompt; whether it found anything, as the shell's own
    /// completion takes Tab otherwise. Before the delayed stage has the spec or the folder it needs, Tab waits for it
    /// and counts as found.
    pub(crate) fn complete_word(&self, view: &TerminalView, raw: bool) -> bool {
        let Some(text) = Self::line(view, raw) else {
            return false;
        };
        match Self::completion_now(view, &text, false) {
            Some((completion, every)) => self.complete_with(view, raw, &text, &completion, &every),
            None => {
                self.tab_after_later(view, raw, &text);
                true
            }
        }
    }

    /// `complete_word` with the candidates of `completion` and `every` for `text`.
    fn complete_with(
        &self,
        view: &TerminalView,
        raw: bool,
        text: &str,
        completion: &Completion,
        every: &[Candidate],
    ) -> bool {
        let text = text.to_string();
        let found = merge(completion, every);
        match found.as_slice() {
            [] => return false,
            [only] => {
                let line = completion.apply(&text, &only.text);
                Self::put(view, raw, &text, &line, completion.start);
            }
            _ => {
                let shown = match widened(completion, &text) {
                    Some(shown) => {
                        Self::put(view, raw, &text, &shown, completion.start);
                        shown
                    }
                    None => text.clone(),
                };
                self.open(view, raw, &shown, Opening::Asked);
            }
        }
        true
    }

    /// Tab or ⌃Space in the field; a beep when nothing fits.
    pub(crate) fn complete_field(&self, view: &TerminalView) {
        if !self.complete_word(view, false) {
            objc2_app_kit::NSBeep();
        }
    }

    /// Opens the menu for `text`, the field's or with `raw` the line at the prompt, as `opening` says; nothing with fewer
    /// than two candidates.
    pub(super) fn open(&self, view: &TerminalView, raw: bool, text: &str, opening: Opening) {
        let completion = view.ivars().completer.completion_for(view, text, raw);
        let every = Self::every_for(view, text, &completion);
        let found = merge(&completion, &every);
        if found.len() < 2 {
            return;
        }
        let font = super::glue::FieldPart::font(view);
        let start = completion.start;
        let mtm = view.mtm();
        let background = NSVisualEffectView::new(mtm);
        background.setMaterial(NSVisualEffectMaterial::Menu);
        background.setBlendingMode(NSVisualEffectBlendingMode::WithinWindow);
        background.setState(NSVisualEffectState::Active);
        background.setWantsLayer(true);
        let increase_contrast = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldIncreaseContrast();
        if let Some(layer) = background.layer() {
            layer.setCornerRadius(8.0);
            layer.setMasksToBounds(true);
            layer.setBorderWidth(if increase_contrast { 1.0 } else { 0.5 });
            let border = if increase_contrast {
                NSColor::secondaryLabelColor()
            } else {
                NSColor::separatorColor()
            };
            layer.setBorderColor(Some(&border.CGColor()));
        }
        let root = NSView::new(mtm);
        root.setWantsLayer(true);
        if let Some(layer) = root.layer() {
            layer.setShadowOpacity(0.25);
            layer.setShadowRadius(10.0);
            layer.setShadowOffset(NSSize::new(0.0, -4.0));
        }
        root.addSubview(&background);
        let rows: Vec<Row> = (0..SHOWN).map(|index| row(mtm, view.id(), index, &font)).collect();
        for row in &rows {
            background.addSubview(&row.view);
        }
        root.setAccessibilityElement(true);
        root.setAccessibilityRole(Some(ide_ui_terminal_render::constant!(
            objc2_app_kit::NSAccessibilityListRole
        )));
        view.addSubview(&root);
        *self.open.borrow_mut() = Some(Menu {
            root,
            background,
            rows,
            raw,
            start,
            every,
            found,
            completion,
            selected: 0,
            first: 0,
            auto: opening == Opening::WhileTyping,
            moved: false,
        });
        self.show(view, text);
    }

    /// Whether the menu at the shell's prompt opened by itself while typing, and whether the user moved its selection.
    pub(super) fn raw_auto(&self) -> Option<(bool, bool)> {
        let menu = self.open.try_borrow().ok()?;
        menu.as_ref()
            .filter(|menu| menu.raw)
            .map(|menu| (menu.auto, menu.moved))
    }

    /// Takes the selected candidate into the line and closes the menu.
    pub(super) fn take_selected(&self, view: &TerminalView) {
        self.choose(view, None);
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open.try_borrow().is_ok_and(|menu| menu.is_some())
    }

    /// Whether the menu is open for the line at the shell's prompt.
    pub(crate) fn raw_is_open(&self) -> bool {
        self.open
            .try_borrow()
            .is_ok_and(|menu| menu.as_ref().is_some_and(|menu| menu.raw))
    }

    /// Closes the menu without looking at the line again, as something else changes it next.
    pub(crate) fn close_quietly(&self) {
        match self.open.try_borrow_mut().map(|mut menu| menu.take()) {
            Ok(Some(menu)) => menu.root.removeFromSuperview(),
            Ok(None) => {}
            Err(_) => self.closing.set(true),
        }
    }

    /// Closes the menu; the suggestion of the field or of the prompt shows again.
    pub(crate) fn close(&self, view: &TerminalView) {
        let Some(menu) = self.open.borrow_mut().take() else {
            return;
        };
        menu.root.removeFromSuperview();
        if menu.raw {
            view.ivars().raw.suggest(view);
        } else {
            view.ivars().field.text_changed(view);
        }
    }

    /// The line changed while the menu is open: it lists what still fits, or closes once nothing does or another word
    /// is being typed.
    pub(crate) fn follow(&self, view: &TerminalView, text: &str) {
        let open = self
            .open
            .try_borrow()
            .ok()
            .and_then(|menu| menu.as_ref().map(|menu| menu.raw));
        let Some(raw) = open else {
            return;
        };
        let completion = view.ivars().completer.completion_for(view, text, raw);
        let every = Self::every_for(view, text, &completion);
        let keep = self.open.borrow_mut().as_mut().is_some_and(|menu| {
            if completion.start != menu.start {
                return false;
            }
            menu.every = every;
            menu.found = merge(&completion, &menu.every);
            menu.completion = completion;
            menu.selected = 0;
            menu.first = 0;
            !menu.found.is_empty()
        });
        if keep {
            self.show(view, text);
        } else {
            self.close_quietly();
        }
    }

    /// A key while the menu is open, with the insertion point where `caret` says: whether the menu took it, or none
    /// when it is not open or leaves the key alone.
    pub(crate) fn key(&self, view: &TerminalView, code: u16, shift: bool, caret: Caret) -> Option<bool> {
        if !self.is_open() {
            return None;
        }
        let down = match menu_key(code, shift, caret == Caret::AtEnd)? {
            MenuKey::Step(down) => down,
            MenuKey::Choose => {
                self.choose(view, None);
                return Some(true);
            }
            MenuKey::Close => {
                self.close(view);
                return Some(true);
            }
        };
        let raw = self.open.borrow_mut().as_mut().map(|menu| {
            menu.moved = true;
            menu.selected = stepped(menu.selected, menu.found.len(), down);
            menu.raw
        })?;
        if let Some(text) = Self::line(view, raw) {
            self.show(view, &text);
        }
        Some(true)
    }

    /// A click on row `row`.
    fn choose_row(&self, view: &TerminalView, row: usize) {
        let first = self.open.borrow().as_ref().map(|menu| menu.first);
        if let Some(first) = first {
            self.choose(view, Some(first + row));
        }
    }

    /// Takes the candidate at `index`, else the selected one, into the line and closes the menu.
    fn choose(&self, view: &TerminalView, index: Option<usize>) {
        let Some(menu) = self.open.borrow_mut().take() else {
            return;
        };
        menu.root.removeFromSuperview();
        let Some(candidate) = menu.found.get(index.unwrap_or(menu.selected)) else {
            return;
        };
        if let Some(text) = Self::line(view, menu.raw) {
            let line = menu.completion.apply(&text, &candidate.text);
            Self::put(view, menu.raw, &text, &line, menu.completion.start);
        }
    }

    /// Where the word being completed starts on the screen: in the field, or with `raw` the cell at the prompt.
    fn anchor(view: &TerminalView, raw: bool, text: &str, start: usize) -> Option<NSRect> {
        if !raw {
            return view.ivars().field.input().and_then(|field| field.rect_of(start, view));
        }
        let (_, cursor) = view.with_session(|session| session.typed_line()).flatten()?;
        let word = text.get(start..).unwrap_or_default().chars().count();
        let point = ide_terminal::Point {
            line: cursor.line,
            column: cursor.column.saturating_sub(word),
        };
        Some(view.metrics().cell_rect(point, 1))
    }

    /// Fills the rows around the selected candidate and places the menu: over the field where the word starts, or
    /// above the prompt's word, below it where there is no room above. In the field the selected candidate shows
    /// faint after the text.
    fn show(&self, view: &TerminalView, text: &str) {
        let Some((raw, start)) = self.open.borrow().as_ref().map(|menu| (menu.raw, menu.start)) else {
            return;
        };
        let anchor = Self::anchor(view, raw, text, start);
        let bounds = view.bounds();
        let room = if raw {
            bounds.size.height
        } else {
            bounds.size.height - ABOVE_FIELD
        };
        let fit = rows_that_fit(room);
        let Some(shown) = self.open.borrow_mut().as_mut().map(|menu| {
            let shown = menu.found.len().min(fit);
            menu.first = crate::palette::first_shown(menu.first, menu.selected, shown, menu.found.len());
            shown
        }) else {
            return;
        };
        let guard = self.open.borrow();
        let Some(menu) = guard.as_ref() else { return };
        let widths = menu.fill(shown);
        let (frame, gap) = menu_frame(bounds.size, anchor, raw, shown, widths);
        menu.root.setFrame(frame);
        menu.background.setFrame(NSRect::new(NSPoint::ZERO, frame.size));
        menu.lay_out(shown, frame.size, TEXT_X + widths.0 + gap, widths.0);
        let preview = menu.found.get(menu.selected).map(|candidate| {
            let line = menu.completion.apply(text, &candidate.text);
            line.trim_end().to_string()
        });
        drop(guard);
        if self.closing.take() {
            self.close_quietly();
            return;
        }
        if raw {
            return;
        }
        let rest = ghost_rest(preview.as_deref(), text);
        let part = &view.ivars().field;
        part.set_suggestion(preview.clone().filter(|_| rest.is_some()), false);
        if let Some(field) = part.input() {
            field.set_ghost(rest);
        }
    }

    #[cfg(feature = "selftest")]
    fn entries(&self) -> Option<Vec<String>> {
        let menu = self.open.borrow();
        let menu = menu.as_ref()?;
        let mut entries: Vec<String> = menu.found.iter().map(|candidate| candidate.text.clone()).collect();
        if menu.selected < entries.len() {
            let selected = entries.remove(menu.selected);
            entries.insert(0, selected);
        }
        Some(entries)
    }
}

#[cfg(feature = "selftest")]
impl TerminalView {
    /// What the open menu lists, the selected one first, for the self-test.
    pub fn menu_entries(&self) -> Option<Vec<String>> {
        self.ivars().menu.entries()
    }

    /// Opens the field's menu as Tab does unless a menu is open, and moves `steps` down in it, for the self-test.
    pub fn menu_drive(&self, steps: usize) {
        let menu = &self.ivars().menu;
        if !menu.is_open() {
            menu.complete_field(self);
        }
        for _ in 0..steps {
            let _ = menu.key(self, 125, false, Caret::Inside);
        }
    }
}

#[cfg(test)]
mod tests;
