//! The inputs that wait for the folders' factories, taken in one after the other: an effect of one input may bring the
//! next while the first is still being handled, and that one waits its turn instead of running inside it.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

use ide_factory::InputKind;

/// Every folder's inputs in the order they came.
#[derive(Default)]
pub(super) struct Inbox {
    waiting: RefCell<VecDeque<(PathBuf, InputKind)>>,
    handling: Cell<bool>,
}

impl Inbox {
    /// Hands `kind` for `root` to `handle` after the inputs that wait already, and whatever comes meanwhile after it;
    /// while an earlier call still hands inputs on, that call takes this one too.
    pub(super) fn put(&self, root: PathBuf, kind: InputKind, handle: impl Fn(PathBuf, InputKind)) {
        self.waiting.borrow_mut().push_back((root, kind));
        if self.handling.get() {
            return;
        }
        let _handling = FlagGuard::raise(&self.handling);
        loop {
            let next = self.waiting.borrow_mut().pop_front();
            let Some((root, kind)) = next else { break };
            handle(root, kind);
        }
    }
}

/// A flag that is up while the guard lives and back as it was once it drops, also when a panic unwinds past it.
#[must_use = "the flag is restored as soon as the guard drops"]
struct FlagGuard<'a>(&'a Cell<bool>, bool);

impl<'a> FlagGuard<'a> {
    fn raise(flag: &'a Cell<bool>) -> Self {
        Self(flag, flag.replace(true))
    }
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.0.set(self.1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_that_comes_while_another_is_handled_waits_its_turn() {
        let inbox = Inbox::default();
        let log = RefCell::new(Vec::new());
        let put = |root: &str, inside: bool| {
            inbox.put(root.into(), InputKind::Tick, |root, _| {
                log.borrow_mut().push(format!("{} begins", root.display()));
                if inside && root.as_os_str() == "a" {
                    inbox.put("b".into(), InputKind::Tick, |_, _| panic!("the outer call hands it on"));
                }
                log.borrow_mut().push(format!("{} ends", root.display()));
            });
        };
        put("a", true);
        put("c", false);
        assert_eq!(
            *log.borrow(),
            ["a begins", "a ends", "b begins", "b ends", "c begins", "c ends"]
        );
    }
}
