//! The timeline: one table row per entry of the thread's own lane.
//!
//! Only rows in view get a card. A row's height is the measured height of its card once it was built at the
//! current width, else an estimate from the entry; a card that turns out taller or shorter than the table thought
//! corrects its row afterwards. A plain stack of cards would build all of them; `usesAutomaticRowHeights` would
//! measure text views before they know their width.

use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::SystemTime;

use ide_thread::{Entry, EntryKind, Thread};
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSScrollView, NSTextView};
use objc2_foundation::NSIndexSet;
use objc2_quartz_core::CADisplayLink;

use super::cards::{Inputs, Part};
use ahead::Deferred;
use entries::Entries;
use follow::Screen;
use heights::Heights;
use stock::Stock;
pub(crate) use table::{TimelineOwner, TimelineTable};

/// Room on the leading side for the line and its dots, at the default text size as all of these.
const LEADING: f64 = 30.0;
/// The leading room of a user message, which stands apart from the line.
const USER_LEADING: f64 = 8.0;
const TRAILING: f64 = 12.0;
const BOTTOM: f64 = 10.0;

/// The room above and below a row's card together, at the text size the user chose.
pub(super) fn around_card() -> f64 {
    crate::row::top() + crate::style::chat(BOTTOM)
}

/// What the cards take from the session behind the timeline.
struct Session {
    cwd: PathBuf,
    abilities: Abilities,
}

/// What the agent behind a timeline can do, which its cards offer.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Abilities {
    /// Whether the session can move a running tool call to the background.
    pub(crate) backgrounds: bool,
    /// Whether the agent signs in by `claude` in a terminal, which an error asking for a sign-in offers.
    pub(crate) signs_in_by_terminal: bool,
}

impl Abilities {
    /// What `agent` can do in a tab, whose session is `driven` when the tab only shows one it did not start.
    pub(crate) fn of(agent: &crate::acp::Agent, driven: bool) -> Abilities {
        let claude = matches!(agent, crate::Agent::Claude);
        Abilities {
            // Only Claude Code moves a running call to the background, and only for the tab's own session.
            backgrounds: claude && !driven,
            signs_in_by_terminal: claude,
        }
    }
}

pub(crate) struct Timeline {
    mtm: MainThreadMarker,
    pub(super) table: Retained<TimelineTable>,
    target: Retained<AnyObject>,
    session: Session,
    screen: Screen,
    entries: RefCell<Entries>,
    heights: RefCell<Heights>,
    stock: Stock,
    deferred: Deferred,
    backlog: backlog::Backlog,
    /// When the rows of entries that still change were last brought up to date.
    pacer: RefCell<pace::Pacer>,
    /// A divider drag changed the width, and the rows are laid out anew once it ends.
    after_drag: Cell<bool>,
    pub(super) expanded: RefCell<HashSet<(u64, Part)>>,
    pub(super) inputs: RefCell<Inputs>,
    pinned: pinned::Pinned,
    /// What the cards draw figures and show pictures large with.
    kit: Rc<ide_ui_agent_kit::State>,
}

impl Timeline {
    pub(crate) fn new(
        mtm: MainThreadMarker,
        target: &AnyObject,
        thread: Arc<Thread>,
        cwd: PathBuf,
        abilities: Abilities,
        kit: Rc<ide_ui_agent_kit::State>,
    ) -> Timeline {
        let table = TimelineTable::new(mtm);
        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), ide_ui_common::style::START_FRAME);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        scroll.setDrawsBackground(false);
        scroll.setDocumentView(Some(&table));
        scroll.setTranslatesAutoresizingMaskIntoConstraints(false);
        table.sizeLastColumnToFit();
        let screen = Screen::new(scroll, &table, target);
        Timeline {
            mtm,
            table,
            target: target.retain(),
            session: Session { cwd, abilities },
            entries: RefCell::new(Entries::new(thread)),
            heights: RefCell::new(Heights::new(screen.width())),
            screen,
            stock: Stock::new(kit.figures()),
            deferred: Deferred::default(),
            backlog: backlog::Backlog::default(),
            pacer: RefCell::new(pace::Pacer::default()),
            after_drag: Cell::new(false),
            expanded: RefCell::new(HashSet::new()),
            inputs: RefCell::new(Inputs::default()),
            pinned: pinned::Pinned::new(mtm),
            kit,
        }
    }

    pub(crate) fn view(&self) -> &NSScrollView {
        self.screen.view()
    }

    pub(crate) fn inputs(&self) -> &RefCell<Inputs> {
        &self.inputs
    }

    pub(crate) fn count(&self) -> usize {
        self.entries.borrow().rows().len()
    }

    fn entry(&self, row: usize) -> Option<Arc<Entry>> {
        self.entries.borrow().at(row).cloned()
    }

    pub(crate) fn follows(&self) -> bool {
        self.screen.follows()
    }

    /// Shows the end at once and follows it from now on.
    pub(crate) fn scroll_to_end(&self) {
        self.screen.to_end(self.count());
    }

    /// Moves a glide to the end on by one frame of `link`.
    pub(crate) fn glide_frame(&self, link: &CADisplayLink) {
        self.screen.glide_frame(link);
    }

    pub(crate) fn toggle(&self, id: u64, part: Part) {
        {
            let mut expanded = self.expanded.borrow_mut();
            if !expanded.remove(&(id, part)) {
                expanded.insert((id, part));
            }
        }
        self.reload_entry(id);
    }

    /// Forgets what is kept by the numbers of entries, as another thread numbers its own anew.
    pub(crate) fn forget_entries(&self) {
        self.expanded.borrow_mut().clear();
        self.inputs.borrow_mut().forget_all();
    }

    /// The text of the plan in `row`, which the keyboard selects passages of.
    pub(crate) fn plan_text_of_row(&self, row: isize) -> Option<Retained<NSTextView>> {
        let entry = usize::try_from(row).ok().and_then(|r| self.entry(r))?;
        self.inputs.borrow().plan_text.get(&entry.id.get()).cloned()
    }

    /// Opens or closes the main part of the card in `row`, as Space or Return on a selected row do.
    pub(crate) fn toggle_row(&self, row: isize) -> bool {
        let entry = usize::try_from(row).ok().and_then(|r| self.entry(r));
        let Some((entry, part)) = entry.and_then(|entry| main_part(&entry).map(|part| (entry, part))) else {
            return false;
        };
        self.toggle(entry.id.get(), part);
        true
    }

    pub(crate) fn focus_view(&self) -> bool {
        self.entries.borrow().focus()
    }

    /// Shows only the conversation, or everything again.
    pub(crate) fn set_focus_view(&self, on: bool) {
        let gone = self.entries.borrow_mut().set_focus(on);
        self.rows_moved(&gone);
        self.table.reloadData();
        self.scroll_to_end();
    }

    /// Scrolls to entry `key` and selects its row.
    pub(crate) fn reveal(&self, key: &str) {
        let Some(row) = self.entries.borrow().owner_row(key) else {
            return;
        };
        self.table.scrollRowToVisible(isize::try_from(row).unwrap_or(0));
        self.table
            .selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(row), false);
    }

    /// Advances the running times of the cards in view; whether any runs.
    pub(crate) fn tick(&self, now: SystemTime) -> bool {
        self.screen.is_visible() && self.stock.tick(now)
    }
}

/// The part of the card of `entry` a key opens or closes.
fn main_part(entry: &Entry) -> Option<Part> {
    match &entry.kind {
        EntryKind::Thought(_) => Some(Part::Thought),
        EntryKind::ToolCall(call) if matches!(call.view, ide_thread::ToolView::Agent { .. }) => Some(Part::Subagent),
        EntryKind::ToolCall(_) => Some(Part::Output),
        EntryKind::PlanApproval(_) => Some(Part::Plan),
        EntryKind::Notice(_) => Some(Part::Detail),
        _ => None,
    }
}

#[cfg(test)]
#[path = "timeline_tests.rs"]
mod tests;

mod ahead;
mod apply;
mod backlog;
mod entries;
mod follow;
mod heights;
pub(crate) mod inline;
mod kept;
mod pace;
mod park;
mod pinned;
mod rows;
mod stock;
mod table;
mod text_size;

#[cfg(feature = "selftest")]
mod selftest_probe;
