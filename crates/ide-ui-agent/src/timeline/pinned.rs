//! The requests that wait for the user, of the agent and of every subagent, pinned above the composer: new entries
//! would push them out of sight in the timeline, which only says that they wait.

use std::cell::{Cell, RefCell};
use std::time::SystemTime;

use ide_thread::Entry;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{NSLayoutConstraint, NSScrollView, NSStackView, NSView};
use objc2_foundation::NSSize;

use super::Timeline;
use crate::cards::{self, Ctx};
use crate::measures::input_width;
use crate::ui;
use ide_ui_common::util::{activate, main_soon};

/// The room between two cards.
const GAP: f64 = 6.0;

pub(super) struct Pinned {
    scroll: Retained<NSScrollView>,
    /// Not flipped, so the scroll view stays at the oldest request at the foot as newer ones come in above it, and no
    /// button moves under the pointer.
    document: Retained<NSView>,
    column: Retained<NSStackView>,
    width: Retained<NSLayoutConstraint>,
    height: Retained<NSLayoutConstraint>,
    /// The cards shown and the width they were built at, the newest first.
    shown: RefCell<Vec<(Entry, Retained<NSView>)>>,
    built_at: Cell<f64>,
}

impl Pinned {
    pub(super) fn new(mtm: MainThreadMarker) -> Pinned {
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ide_ui_common::style::START_FRAME);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.setHidden(true);
        let document = NSView::new(mtm);
        let column = ui::column(mtm, GAP, &[]);
        ui::keep_spacing(&column, GAP);
        document.addSubview(&column);
        scroll.setDocumentView(Some(&document));
        let width = column.widthAnchor().constraintEqualToConstant(0.0);
        let height = scroll.heightAnchor().constraintEqualToConstant(0.0);
        // Gives way to the limit the tab sets, beyond which the cards scroll.
        height.setPriority(700.0);
        activate([
            column
                .leadingAnchor()
                .constraintEqualToAnchor(&document.leadingAnchor()),
            column.bottomAnchor().constraintEqualToAnchor(&document.bottomAnchor()),
            width.clone(),
            height.clone(),
        ]);
        Pinned {
            scroll,
            document,
            column,
            width,
            height,
            shown: RefCell::new(Vec::new()),
            built_at: Cell::new(0.0),
        }
    }

    /// Shows a card for each of `waiting`, the newest first; one that did not change keeps its card, and with it the
    /// focus and what the user typed. Whether the pinned requests take another height now.
    fn show(&self, waiting: Vec<Entry>, width: f64, build: impl Fn(&Entry) -> Retained<NSView>) -> bool {
        let same_width = (self.built_at.replace(width) - width).abs() < 0.5;
        let mut old = self.shown.take();
        if same_width && old.iter().map(|(entry, _)| entry).eq(waiting.iter()) {
            self.shown.replace(old);
            return false;
        }
        let new: Vec<(Entry, Retained<NSView>)> = waiting
            .into_iter()
            .map(|entry| {
                let kept = old.iter().position(|(shown, _)| same_width && *shown == entry);
                let view = kept.map_or_else(|| build(&entry), |at| old.remove(at).1);
                (entry, view)
            })
            .collect();
        for (_, view) in old {
            view.removeFromSuperview();
        }
        self.width.setConstant(width);
        for (place, (_, view)) in new.iter().enumerate() {
            // SAFETY: Only compares the views' addresses.
            if unsafe { view.superview() }.is_none() {
                let place = isize::try_from(place).unwrap_or(0);
                self.column.insertArrangedSubview_atIndex(view, place);
                view.setTranslatesAutoresizingMaskIntoConstraints(false);
                view.widthAnchor()
                    .constraintEqualToAnchor(&self.column.widthAnchor())
                    .setActive(true);
            }
        }
        let height = if new.is_empty() {
            0.0
        } else {
            self.column.fittingSize().height.ceil()
        };
        let moved = (self.height.constant() - height).abs() > 0.5;
        self.document.setFrameSize(NSSize::new(width, height));
        self.height.setConstant(height);
        self.scroll.setHidden(new.is_empty());
        self.shown.replace(new);
        self.scroll.flashScrollers();
        moved
    }

    /// Has the card of entry `id`, or every card, built again the next time.
    fn forget(&self, id: Option<u64>) {
        let gone: Vec<_> = {
            let mut shown = self.shown.borrow_mut();
            let (gone, kept) = std::mem::take(&mut *shown)
                .into_iter()
                .partition(|(entry, _)| id.is_none_or(|id| entry.id.get() == id));
            *shown = kept;
            gone
        };
        for (_, view) in gone {
            view.removeFromSuperview();
        }
    }
}

impl Timeline {
    /// The view of the pinned requests, which hides while none waits.
    pub(crate) fn pinned_view(&self) -> &NSScrollView {
        &self.pinned.scroll
    }

    #[cfg(feature = "selftest")]
    pub(crate) fn pinned_count(&self) -> usize {
        self.pinned.shown.borrow().len()
    }

    /// Brings the pinned requests up to date with the thread and the width of the tab.
    pub(super) fn show_pinned(&self) {
        let thread = self.entries.borrow().thread().clone();
        let mut waiting: Vec<Entry> = thread.pending_requests().into_iter().cloned().collect();
        waiting.reverse();
        let width = input_width(self.screen.width());
        let moved = self.pinned.show(waiting, width, |entry| {
            let expanded = self.expanded.borrow();
            let ctx = Ctx {
                kit: &self.kit,
                mtm: self.mtm,
                width,
                thread: &thread,
                expanded: &expanded,
                target: &self.target,
                cwd: &self.session.cwd,
                inputs: &self.inputs,
                live: self.stock.live(),
                backgrounds: self.session.abilities.backgrounds,
                signs_in_by_terminal: self.session.abilities.signs_in_by_terminal,
                nested: false,
                pinned: true,
                now: SystemTime::now(),
            };
            cards::build(&ctx, entry)
        });
        // The timeline above gets the rest of the height only with the next layout pass, and its table may not have the
        // new rows yet.
        if moved && self.follows() {
            main_soon(self.table.later(|owner| {
                let timeline = owner.timeline();
                if let Some(window) = timeline.view().window() {
                    window.layoutIfNeeded();
                }
                if timeline.follows() && !timeline.is_parked() {
                    timeline.scroll_to_end();
                }
            }));
        }
    }

    /// Builds the pinned card of entry `id`, or every one, anew.
    pub(super) fn rebuild_pinned(&self, id: Option<u64>) {
        self.pinned.forget(id);
        self.show_pinned();
    }

    /// Lets go of the pinned cards, as the tab closes.
    pub(super) fn close_pinned(&self) {
        self.pinned.forget(None);
    }
}
