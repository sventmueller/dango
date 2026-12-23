//! Which window tabs of a window are open and which of them is in front.

use std::cell::RefCell;
use std::rc::Rc;

/// The open tabs, in the order they opened, and the one in front, which has the sidebar.
pub struct OpenTabs<T> {
    tabs: RefCell<Vec<Rc<T>>>,
    front: RefCell<Option<Rc<T>>>,
}

impl<T> Default for OpenTabs<T> {
    fn default() -> OpenTabs<T> {
        OpenTabs {
            tabs: RefCell::default(),
            front: RefCell::default(),
        }
    }
}

impl<T> OpenTabs<T> {
    pub fn all(&self) -> Vec<Rc<T>> {
        self.tabs.borrow().clone()
    }

    pub fn count(&self) -> usize {
        self.tabs.borrow().len()
    }

    pub fn add(&self, tab: Rc<T>) {
        self.tabs.borrow_mut().push(tab);
    }

    pub fn holds(&self, tab: &Rc<T>) -> bool {
        self.tabs.borrow().iter().any(|own| Rc::ptr_eq(own, tab))
    }

    pub fn find(&self, wanted: impl Fn(&T) -> bool) -> Option<Rc<T>> {
        self.tabs.borrow().iter().find(|tab| wanted(tab)).cloned()
    }

    pub fn front(&self) -> Option<Rc<T>> {
        self.front.borrow().clone()
    }

    pub fn is_front(&self, tab: &Rc<T>) -> bool {
        self.front.borrow().as_ref().is_some_and(|front| Rc::ptr_eq(front, tab))
    }

    /// Counts `tab` as the one in front, or none.
    pub fn set_front(&self, tab: Option<Rc<T>>) {
        let before = self.front.replace(tab);
        drop(before);
    }

    /// Takes `tab` out. If it was in front, none is any more, and the answer is the tab to bring there: `neighbour`,
    /// else the one open longest.
    pub fn remove(&self, tab: &Rc<T>, neighbour: Option<Rc<T>>) -> Option<Rc<T>> {
        self.tabs.borrow_mut().retain(|own| !Rc::ptr_eq(own, tab));
        if !self.is_front(tab) {
            return None;
        }
        self.set_front(None);
        neighbour.or_else(|| self.tabs.borrow().first().cloned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> (OpenTabs<u8>, [Rc<u8>; 3]) {
        let tabs = [Rc::new(1), Rc::new(2), Rc::new(3)];
        let open = OpenTabs::default();
        for tab in &tabs {
            open.add(Rc::clone(tab));
        }
        (open, tabs)
    }

    #[test]
    fn a_tab_behind_that_closes_leaves_the_front_alone() {
        let (open, [first, second, third]) = three();
        open.set_front(Some(second.clone()));
        assert_eq!(open.remove(&first, Some(third.clone())), None);
        assert!(open.is_front(&second) && !open.holds(&first));
        assert_eq!(open.all(), [second, third]);
    }

    #[test]
    fn the_tab_in_front_gives_way_to_its_neighbour() {
        let (open, [first, second, third]) = three();
        open.set_front(Some(second.clone()));
        let next = open.remove(&second, Some(third.clone()));
        assert!(next.is_some_and(|next| Rc::ptr_eq(&next, &third)));
        assert!(open.front().is_none());
        assert!(open.holds(&first));
    }

    #[test]
    fn without_a_neighbour_the_tab_open_longest_comes_to_the_front() {
        let (open, [first, second, third]) = three();
        open.set_front(Some(third.clone()));
        assert!(open.remove(&third, None).is_some_and(|next| Rc::ptr_eq(&next, &first)));
        open.set_front(Some(first.clone()));
        assert!(open.remove(&first, None).is_some_and(|next| Rc::ptr_eq(&next, &second)));
        open.set_front(Some(second.clone()));
        assert_eq!(open.remove(&second, None), None);
        assert_eq!(open.count(), 0);
    }

    #[test]
    fn tabs_that_look_alike_are_told_apart() {
        let open = OpenTabs::default();
        let (one, other) = (Rc::new(7), Rc::new(7));
        open.add(one.clone());
        open.set_front(Some(one.clone()));
        assert!(open.holds(&one) && !open.holds(&other) && !open.is_front(&other));
        assert_eq!(
            open.find(|tab| *tab == 7).as_ref().map(Rc::as_ptr),
            Some(Rc::as_ptr(&one))
        );
    }
}
