//! Whose size a terminal has (docs/phase-33.md, E497): that of the view somebody last typed in. A plain view, a window
//! at the Mac, takes it when it attaches as well; a framed one changes nothing until it is used.

/// Columns and rows.
pub(super) type Cells = (u16, u16);

struct Place {
    view: u64,
    framed: bool,
    size: Cells,
    /// The turn it was last used in, 0 before its first.
    used: u64,
}

/// The size of one terminal and those its views have room for.
pub(super) struct Sizes {
    now: Cells,
    turn: u64,
    views: Vec<Place>,
}

impl Sizes {
    pub(super) fn new(now: Cells) -> Sizes {
        Sizes {
            now,
            turn: 0,
            views: Vec::new(),
        }
    }

    /// The terminal's size.
    pub(super) fn now(&self) -> Cells {
        self.now
    }

    /// Adds `view` with room for `size`; the terminal's new size where that changes it.
    pub(super) fn join(&mut self, view: u64, framed: bool, size: Cells) -> Option<Cells> {
        self.views.push(Place {
            view,
            framed,
            size,
            used: 0,
        });
        if framed { None } else { self.used(view) }
    }

    /// Somebody used `view`, whose size the terminal takes; the new one where that changes it.
    pub(super) fn used(&mut self, view: u64) -> Option<Cells> {
        self.turn += 1;
        let turn = self.turn;
        self.views.iter_mut().find(|place| place.view == view)?.used = turn;
        self.follow()
    }

    /// `view` has room for `size` now; the terminal's new size where the view sets it.
    pub(super) fn has_room(&mut self, view: u64, size: Cells) -> Option<Cells> {
        self.views.iter_mut().find(|place| place.view == view)?.size = size;
        self.follow()
    }

    /// A client asked for `size` without a view of its own, as a window at the Mac does for its plain one.
    pub(super) fn asked(&mut self, size: Cells) -> Option<Cells> {
        let plain = (self.views.iter_mut().filter(|place| !place.framed)).max_by_key(|place| place.used);
        if let Some(place) = plain {
            place.size = size;
        }
        match self.leading() {
            Some(_) => self.follow(),
            None => self.set(size),
        }
    }

    /// `view` is gone; the terminal's new size where the view had set it.
    pub(super) fn leave(&mut self, view: u64) -> Option<Cells> {
        self.views.retain(|place| place.view != view);
        self.follow()
    }

    /// Whether the view that sets the size is a plain one, whose emulator answers what the program asks its terminal.
    pub(super) fn plain_leads(&self) -> bool {
        self.leading().is_some_and(|place| !place.framed)
    }

    /// The view used last, `None` while nobody used one that is still there.
    fn leading(&self) -> Option<&Place> {
        (self.views.iter().filter(|place| place.used > 0)).max_by_key(|place| place.used)
    }

    fn follow(&mut self) -> Option<Cells> {
        let size = self.leading()?.size;
        self.set(size)
    }

    fn set(&mut self, size: Cells) -> Option<Cells> {
        if size == self.now || size.0 == 0 || size.1 == 0 {
            return None;
        }
        self.now = size;
        Some(size)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAC: Cells = (120, 40);
    const PHONE: Cells = (48, 30);

    #[test]
    fn a_framed_view_changes_nothing_until_it_is_used_and_the_mac_takes_the_size_back() {
        let mut sizes = Sizes::new((80, 24));
        assert_eq!(
            sizes.join(1, false, MAC),
            Some(MAC),
            "a window at the Mac takes it at once"
        );
        assert_eq!(sizes.join(2, true, PHONE), None);
        assert_eq!(
            sizes.has_room(2, (50, 30)),
            None,
            "turning the iPhone changes nothing yet"
        );
        assert!(sizes.plain_leads());
        assert_eq!(sizes.used(2), Some((50, 30)));
        assert!(!sizes.plain_leads());
        assert_eq!(sizes.used(2), None, "the next key changes nothing");
        assert_eq!(sizes.has_room(2, PHONE), Some(PHONE), "it leads, so its size counts");
        assert_eq!(sizes.used(1), Some(MAC));
        assert_eq!(sizes.now(), MAC);
    }

    #[test]
    fn when_the_leading_view_goes_the_one_used_before_it_leads() {
        let mut sizes = Sizes::new((80, 24));
        sizes.join(1, false, MAC);
        sizes.join(2, true, PHONE);
        sizes.join(3, true, (60, 20));
        sizes.used(2);
        sizes.used(3);
        assert_eq!(sizes.leave(3), Some(PHONE));
        assert_eq!(sizes.leave(2), Some(MAC));
        assert_eq!(sizes.leave(1), None, "with nobody left the size stays");
        assert_eq!(sizes.now(), MAC);
    }

    #[test]
    fn a_view_nobody_used_never_leads() {
        let mut sizes = Sizes::new((80, 24));
        sizes.join(1, false, MAC);
        sizes.join(2, true, PHONE);
        assert_eq!(sizes.leave(1), None);
        assert_eq!(sizes.now(), MAC);
    }

    #[test]
    fn a_window_resized_while_the_iphone_leads_waits_for_its_turn() {
        let mut sizes = Sizes::new((80, 24));
        sizes.join(1, false, MAC);
        sizes.join(2, true, PHONE);
        sizes.used(2);
        assert_eq!(sizes.asked((100, 35)), None);
        assert_eq!(sizes.used(1), Some((100, 35)));
        assert_eq!(sizes.asked((90, 35)), Some((90, 35)));
    }

    #[test]
    fn without_a_view_a_client_sets_the_size_and_no_size_is_none() {
        let mut sizes = Sizes::new((80, 24));
        assert_eq!(sizes.asked((100, 30)), Some((100, 30)));
        sizes.join(1, true, (0, 0));
        assert_eq!(sizes.used(1), None, "a view that does not know its size yet");
        assert_eq!(sizes.now(), (100, 30));
    }
}
