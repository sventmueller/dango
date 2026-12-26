//! The list of completions of a compose field: files of the project, the terminal, the browser, slash commands.

use std::cell::{Cell, RefCell};
use std::ops::Range;

use objc2::rc::Retained;
use objc2::runtime::NSObject;
use objc2::{MainThreadMarker, sel};
use objc2_app_kit::{NSAccessibility, NSBox, NSCellImagePosition, NSColor, NSStackView, NSView};
use splat_i18n::t;

use super::style;
use super::ui;
use ide_ui_common::build;
use ide_ui_common::paint;
use ide_ui_common::util::{ns, symbol};

/// How many completions show at most.
pub const SHOWN: usize = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub label: String,
    pub detail: String,
    /// What replaces the typed mention.
    pub insert: String,
    pub symbol: &'static str,
}

pub struct Suggestions {
    pub view: Retained<NSBox>,
    column: Retained<NSStackView>,
    /// Answers `ideFieldSuggest:` for the row clicked.
    target: Retained<NSObject>,
    items: RefCell<Vec<Item>>,
    /// The rows in the list, with the item each shows and whether it shows it chosen.
    rows: RefCell<Vec<(Item, bool, Retained<NSBox>)>>,
    selected: Cell<usize>,
    /// The bytes of the field's text the chosen completion replaces.
    range: RefCell<Range<usize>>,
    offers: Offers,
}

/// Counts what the list offered, so that a late answer to the question of an older offer is dropped.
#[derive(Default)]
struct Offers(Cell<u64>);

impl Offers {
    /// The number of a new offer.
    fn next(&self) -> u64 {
        self.0.set(self.0.get() + 1);
        self.0.get()
    }

    fn is_current(&self, offer: u64) -> bool {
        self.0.get() == offer
    }
}

impl Suggestions {
    pub fn new(mtm: MainThreadMarker, target: &NSObject) -> Suggestions {
        let column = ui::column(mtm, 0.0, &[]);
        let view = ui::framed_kept(
            mtm,
            &column,
            &paint::border(),
            Some(&paint::raised()),
            8.0,
            ui::insets(4.0, 4.0, 4.0, 4.0),
        );
        view.setHidden(true);
        column.setAccessibilityLabel(Some(&ns(t("Vorschläge"))));
        Suggestions {
            view,
            column,
            target: objc2::Message::retain(target),
            items: RefCell::new(Vec::new()),
            rows: RefCell::new(Vec::new()),
            selected: Cell::new(0),
            range: RefCell::new(0..0),
            offers: Offers::default(),
        }
    }

    pub fn is_shown(&self) -> bool {
        !self.view.isHidden()
    }

    /// Shows `items` for what is typed at `range`, the first chosen; the number under which [`Suggestions::answer`]
    /// adds to them. Answers to earlier offers are dropped.
    pub fn offer(&self, items: Vec<Item>, range: Range<usize>) -> u64 {
        let offer = self.offers.next();
        self.show(items, range);
        offer
    }

    /// Shows `items` in place of those of `offer`, unless the user typed on since.
    pub fn answer(&self, offer: u64, items: Vec<Item>, range: Range<usize>) {
        if self.offers.is_current(offer) {
            self.show(items, range);
        }
    }

    fn show(&self, items: Vec<Item>, range: Range<usize>) {
        *self.range.borrow_mut() = range;
        let items: Vec<Item> = items.into_iter().take(SHOWN).collect();
        let empty = items.is_empty();
        *self.items.borrow_mut() = items;
        self.selected.set(0);
        self.draw();
        self.view.setHidden(empty);
    }

    /// Hides the list; answers still on their way are dropped.
    pub fn hide(&self) {
        self.offers.next();
        self.view.setHidden(true);
        self.items.borrow_mut().clear();
    }

    /// Moves the choice by `by` rows, wrapping around.
    pub fn step(&self, by: isize) {
        let count = self.items.borrow().len();
        if count == 0 {
            return;
        }
        let count = isize::try_from(count).unwrap_or(1);
        let next = (isize::try_from(self.selected.get()).unwrap_or(0) + by).rem_euclid(count);
        self.selected.set(usize::try_from(next).unwrap_or(0));
        self.draw();
    }

    pub fn choose(&self, index: usize) {
        if index < self.items.borrow().len() {
            self.selected.set(index);
        }
    }

    pub fn chosen(&self) -> Option<(Item, Range<usize>)> {
        let item = self.items.borrow().get(self.selected.get()).cloned()?;
        Some((item, self.range.borrow().clone()))
    }

    /// Builds every row anew, at the text size of now.
    pub fn text_size_changed(&self) {
        for (_, _, frame) in self.rows.borrow_mut().drain(..) {
            self.column.removeArrangedSubview(&frame);
            frame.removeFromSuperview();
        }
        self.draw();
    }

    /// Brings the rows to the items, building only those whose item changed.
    fn draw(&self) {
        let Some(mtm) = ide_core::main_thread::marker() else {
            return;
        };
        let selected = self.selected.get();
        let items = self.items.borrow();
        let mut rows = self.rows.borrow_mut();
        let kept = items.len().min(rows.len());
        for old in rows.drain(kept..) {
            self.column.removeArrangedSubview(&old.2);
            old.2.removeFromSuperview();
        }
        for (n, item) in items.iter().enumerate() {
            let chosen = n == selected;
            match rows.get_mut(n) {
                Some((shown, was, frame)) if shown == item => {
                    if *was != chosen {
                        *was = chosen;
                        frame.setFillColor(&fill(chosen));
                    }
                }
                Some(slot) => {
                    let frame = self.row(mtm, item, n, chosen);
                    self.column.removeArrangedSubview(&slot.2);
                    slot.2.removeFromSuperview();
                    self.column
                        .insertArrangedSubview_atIndex(&frame, isize::try_from(n).unwrap_or(isize::MAX));
                    full_width(&self.column, &frame);
                    *slot = (item.clone(), chosen, frame);
                }
                None => {
                    let frame = self.row(mtm, item, n, chosen);
                    ui::add_full_width(&self.column, &frame);
                    rows.push((item.clone(), chosen, frame));
                }
            }
        }
    }

    fn row(&self, mtm: MainThreadMarker, item: &Item, index: usize, chosen: bool) -> Retained<NSBox> {
        let button = build::button(mtm, &item.label, &self.target, sel!(ideFieldSuggest:));
        button.setTag(isize::try_from(index).unwrap_or(-1));
        button.setBordered(false);
        button.setImage(symbol(item.symbol, &item.label).as_deref());
        button.setImagePosition(NSCellImagePosition::ImageLeading);
        button.setFont(Some(&style::chat_body()));
        ide_ui_common::util::set_label(&button, Some(&format!("{} {}", item.label, item.detail)));
        ui::hug(&button);
        let detail = ui::label(mtm, &item.detail, &style::chat_small(), &paint::text_muted());
        let spacer = ui::spacer(mtm);
        let line = ui::row(mtm, 6.0, &[&button, &detail, &spacer]);
        let frame = ui::framed(
            mtm,
            &line,
            &NSColor::clearColor(),
            Some(&fill(chosen)),
            5.0,
            ui::insets(2.0, 6.0, 2.0, 6.0),
        );
        frame.setBorderWidth(0.0);
        frame
    }
}

/// The background of a row, marked when it is the chosen one.
fn fill(chosen: bool) -> Retained<NSColor> {
    if chosen {
        paint::selected().colorWithAlphaComponent(0.18)
    } else {
        NSColor::clearColor()
    }
}

/// Holds `view`, which `stack` arranges, as wide as the stack.
fn full_width(stack: &NSStackView, view: &NSView) {
    view.setTranslatesAutoresizingMaskIntoConstraints(false);
    view.widthAnchor()
        .constraintEqualToAnchor(&stack.widthAnchor())
        .setActive(true);
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_late_as_soon_as_the_list_offers_something_else() {
        let offers = Offers::default();
        let files = offers.next();
        assert!(offers.is_current(files));
        let bare_mention = offers.next();
        assert!(
            !offers.is_current(files),
            "an offer that asks no question drops the answer too"
        );
        assert!(offers.is_current(bare_mention));
    }
}
