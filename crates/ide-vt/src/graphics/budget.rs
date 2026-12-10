//! One limit on the pixels of all terminals that share it (E27, E202): hidden workspaces keep their terminals running,
//! so each terminal's own quota alone would let the app's images grow with the number of terminals. The owner creates
//! one `ImageBudget` and hands it to every terminal; a terminal reports what it keeps, and where all of them keep more
//! than the limit, those shown least recently give up images first, those on screen last. A terminal is asked through
//! the waker it registered and gives them up when it next runs (`Terminal::keep_image_budget`), so no terminal reaches
//! into another's screen. The bytes of transmissions still arriving or waiting for their decode count against a second
//! limit, so many terminals cannot each hold a large one at once.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

/// The most bytes of pixels all terminals sharing a budget keep, unless the owner chose another limit.
pub(crate) const PIXELS: usize = 512 << 20;
/// The most bytes of transmissions all terminals sharing a budget hold while they arrive or wait for their decode;
/// at least one terminal's largest transmission (`load::MOST_DATA`).
pub(crate) const LOADING: usize = 512 << 20;

/// Wakes a terminal so it gives up what the budget asked of it.
pub type Waker = Arc<dyn Fn() + Send + Sync>;

/// The budget all terminals of an app share; clones are the same budget.
#[derive(Clone)]
pub struct ImageBudget(Arc<Mutex<Ledger>>);

impl Default for ImageBudget {
    fn default() -> ImageBudget {
        ImageBudget::new(PIXELS, LOADING)
    }
}

impl std::fmt::Debug for ImageBudget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let ledger = self.ledger();
        f.debug_struct("ImageBudget")
            .field("pixels", &ledger.pixels)
            .field("used", &ledger.used())
            .field("loading", &ledger.loading)
            .finish_non_exhaustive()
    }
}

struct Ledger {
    pixels: usize,
    loading_limit: usize,
    loading: usize,
    members: Vec<Member>,
    next: u64,
}

struct Member {
    id: u64,
    bytes: usize,
    /// Bytes the budget asked it to give up that it has not yet.
    owed: Arc<AtomicUsize>,
    visible: bool,
    /// When it last showed its images; none where it never did.
    shown: Option<Instant>,
    wake: Waker,
}

impl Member {
    fn kept(&self) -> usize {
        self.bytes.saturating_sub(self.owed.load(Ordering::Acquire))
    }
}

impl Ledger {
    fn used(&self) -> usize {
        self.members.iter().map(Member::kept).sum()
    }
}

impl ImageBudget {
    /// A budget of `pixels` bytes of images and `loading` bytes of transmissions under way.
    pub fn new(pixels: usize, loading: usize) -> ImageBudget {
        ImageBudget(Arc::new(Mutex::new(Ledger {
            pixels,
            loading_limit: loading,
            loading: 0,
            members: Vec::new(),
            next: 0,
        })))
    }

    /// The bytes of pixels the terminals keep, less what they were asked to give up.
    pub fn used(&self) -> usize {
        self.ledger().used()
    }

    /// The bytes of transmissions under way.
    pub fn loading(&self) -> usize {
        self.ledger().loading
    }

    fn ledger(&self) -> MutexGuard<'_, Ledger> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A terminal's place in the budget, woken through `wake` when it should give up images.
    pub(crate) fn join(&self, wake: Waker) -> Share {
        let owed = Arc::new(AtomicUsize::new(0));
        let id = {
            let mut ledger = self.ledger();
            ledger.next += 1;
            let id = ledger.next;
            ledger.members.push(Member {
                id,
                bytes: 0,
                owed: Arc::clone(&owed),
                visible: false,
                shown: None,
                wake,
            });
            id
        };
        Share {
            budget: self.clone(),
            id,
            owed,
        }
    }
}

/// A terminal's place in an `ImageBudget`; leaving it when dropped.
pub(crate) struct Share {
    budget: ImageBudget,
    id: u64,
    owed: Arc<AtomicUsize>,
}

impl std::fmt::Debug for Share {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Share").field("id", &self.id).finish_non_exhaustive()
    }
}

impl Drop for Share {
    fn drop(&mut self) {
        self.budget.ledger().members.retain(|member| member.id != self.id);
    }
}

impl Share {
    /// The bytes the budget asked this terminal to give up.
    pub(crate) fn owed(&self) -> usize {
        self.owed.load(Ordering::Acquire)
    }

    /// Records that the terminal keeps `bytes` of pixels, which settles what it owed; the bytes it must give up at
    /// once where all terminals together keep more than the limit and it is next in line. The others in line are
    /// asked and woken.
    pub(crate) fn report(&self, bytes: usize) -> usize {
        let (own, wake) = {
            let mut ledger = self.budget.ledger();
            let Some(index) = ledger.members.iter().position(|member| member.id == self.id) else {
                return 0;
            };
            ledger.members[index].bytes = bytes;
            self.owed.store(0, Ordering::Release);
            let mut over = ledger.used().saturating_sub(ledger.pixels);
            let mut order: Vec<&Member> = ledger.members.iter().collect();
            order.sort_by_key(|member| (member.visible, member.shown));
            let (mut own, mut wake) = (0, Vec::new());
            for member in order {
                if over == 0 {
                    break;
                }
                let take = member.kept().min(over);
                if take == 0 {
                    continue;
                }
                over -= take;
                if member.id == self.id {
                    own += take;
                } else {
                    member.owed.fetch_add(take, Ordering::AcqRel);
                    wake.push(Arc::clone(&member.wake));
                }
            }
            (own, wake)
        };
        for wake in wake {
            wake();
        }
        own
    }

    /// Notes that the terminal shows its images now.
    pub(crate) fn shown(&self) {
        let mut ledger = self.budget.ledger();
        if let Some(member) = ledger.members.iter_mut().find(|member| member.id == self.id) {
            member.shown = Some(Instant::now());
        }
    }

    /// Notes whether the terminal is on screen.
    pub(crate) fn set_visible(&self, visible: bool) {
        let mut ledger = self.budget.ledger();
        if let Some(member) = ledger.members.iter_mut().find(|member| member.id == self.id) {
            member.visible = visible;
            member.shown = Some(Instant::now());
        }
    }

    /// Room for `bytes` of a transmission under way, while the returned hold lasts; none where all terminals hold
    /// too much already.
    pub(crate) fn hold(&self, bytes: usize) -> Option<Held> {
        let mut held = Held {
            budget: self.budget.clone(),
            bytes: 0,
        };
        held.grow(bytes).then_some(held)
    }
}

/// Bytes of a transmission under way counted against the budget until dropped.
pub(crate) struct Held {
    budget: ImageBudget,
    bytes: usize,
}

impl std::fmt::Debug for Held {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Held")
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl Held {
    /// Takes `bytes` more; false, taking none, where the budget has no room for them.
    pub(crate) fn grow(&mut self, bytes: usize) -> bool {
        let mut ledger = self.budget.ledger();
        let total = ledger.loading.saturating_add(bytes);
        if total > ledger.loading_limit {
            return false;
        }
        ledger.loading = total;
        self.bytes += bytes;
        true
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        let mut ledger = self.budget.ledger();
        ledger.loading = ledger.loading.saturating_sub(self.bytes);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;

    fn member(budget: &ImageBudget) -> (Share, Arc<AtomicBool>) {
        let woken = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&woken);
        (
            budget.join(Arc::new(move || flag.store(true, Ordering::Release))),
            woken,
        )
    }

    #[test]
    fn past_the_limit_the_hidden_terminal_shown_least_recently_gives_up_first() {
        let budget = ImageBudget::new(100, 100);
        let (visible, visible_woken) = member(&budget);
        let (old, old_woken) = member(&budget);
        let (recent, recent_woken) = member(&budget);
        visible.set_visible(true);
        old.set_visible(false);
        recent.set_visible(false);
        assert_eq!(visible.report(40), 0);
        assert_eq!(old.report(30), 0);
        assert_eq!(recent.report(30), 0);
        assert_eq!(budget.used(), 100);
        assert_eq!(visible.report(80), 0, "the terminal adding is not next in line");
        assert_eq!(old.owed(), 30, "the one hidden longest gives up all it has");
        assert_eq!(recent.owed(), 10, "the next hidden one gives up the rest");
        assert_eq!(visible.owed(), 0);
        assert!(old_woken.load(Ordering::Acquire) && recent_woken.load(Ordering::Acquire));
        assert!(!visible_woken.load(Ordering::Acquire));
        assert_eq!(budget.used(), 100);
        assert_eq!(old.report(0), 0);
        assert_eq!(old.owed(), 0, "reporting what it keeps settles what it owed");
    }

    #[test]
    fn a_terminal_alone_past_the_limit_gives_up_its_own_and_leaving_frees_its_share() {
        let budget = ImageBudget::new(100, 100);
        let (only, _) = member(&budget);
        assert_eq!(only.report(150), 50);
        drop(only);
        assert_eq!(budget.used(), 0);
    }

    #[test]
    fn transmissions_under_way_share_one_limit_until_their_holds_go() {
        let budget = ImageBudget::new(100, 100);
        let (a, _) = member(&budget);
        let (b, _) = member(&budget);
        let mut first = a.hold(60).expect("room for the first");
        assert!(b.hold(50).is_none(), "no room left for the second");
        assert!(!first.grow(50));
        assert!(first.grow(40));
        assert_eq!(budget.loading(), 100);
        drop(first);
        assert_eq!(budget.loading(), 0);
        assert!(b.hold(50).is_some());
    }
}
