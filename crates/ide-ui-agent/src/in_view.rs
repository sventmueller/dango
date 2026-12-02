//! A watch that tells when a view of the agent tab comes into view, or back onto the screen, and when it stayed out
//! of it or off the screen, which parks the timeline of a tab nobody sees.

use std::cell::{Cell, RefCell};
use std::time::Duration;

use ide_ui_common::util::{Observation, observe_window_visibility};
use objc2::rc::{Retained, Weak};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSView, NSWindowOcclusionState};
use objc2_foundation::NSObjectProtocol;

pub(crate) use ide_ui_common::panel::{announce, in_front};
use ide_ui_common::util::guarded;

pub(crate) fn out_of_view(view: &NSView) -> bool {
    view.isHiddenOrHasHiddenAncestor() || !view.window().is_some_and(|window| in_front(&window))
}

/// Whether some of `view`'s window shows on a screen: it is not covered by other windows, on another Space or behind
/// a locked screen.
fn on_screen(view: &NSView) -> bool {
    view.window()
        .is_some_and(|window| window.occlusionState().contains(NSWindowOcclusionState::Visible))
}

/// What a watched view's move into or out of view sets off.
#[derive(Debug, PartialEq, Eq)]
struct Moved {
    /// It came into view, or back onto the screen.
    came: bool,
    /// The time it stays away starts, or with `Some(false)` ends.
    away: Option<bool>,
}

/// What it sets off that a view went from `before` to `now`, each whether it is in view and whether it shows on a
/// screen; `before` is `None` the first time.
fn moved(before: Option<(bool, bool)>, now: (bool, bool)) -> Moved {
    let (visible, seen) = now;
    let (was_visible, was_seen) = before.map_or((None, None), |(visible, seen)| (Some(visible), Some(seen)));
    Moved {
        came: (visible && was_visible != Some(true)) || (seen && was_seen != Some(true)),
        away: (was_seen != Some(seen)).then_some(!seen),
    }
}

struct Watch {
    came: Box<dyn Fn()>,
    /// What runs once the view stayed out of view or off the screen for the time given, in seconds.
    away: Option<(Box<dyn Fn()>, f64)>,
    /// Whether it was in view and on a screen when last looked at.
    shown: Cell<Option<(bool, bool)>>,
    observations: RefCell<Vec<Observation>>,
}

define_class!(
    // SAFETY: NSView has no subclassing requirements and `InViewWatch` does not implement Drop; objc2 drops its ivars
    // when the view is deallocated.
    /// An empty view that tells when it, or the view it sits in, comes into view and when it stayed out of it.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentInViewWatch"]
    #[ivars = Watch]
    struct InViewWatch;

    unsafe impl NSObjectProtocol for InViewWatch {}

    impl InViewWatch {
        #[unsafe(method(viewDidUnhide))]
        fn did_unhide(&self) {
            guarded((), || self.check_soon());
        }

        #[unsafe(method(viewDidHide))]
        fn did_hide(&self) {
            guarded((), || self.check_soon());
        }

        #[unsafe(method(viewDidMoveToWindow))]
        fn did_move_to_window(&self) {
            guarded((), || self.watch_window());
        }

        #[unsafe(method(ideAgentCheckVisibility))]
        fn check_visibility(&self) {
            guarded((), || {
                let visible = !out_of_view(self);
                let now = (visible, visible && on_screen(self));
                let moved = moved(self.ivars().shown.replace(Some(now)), now);
                match moved.away {
                    Some(true) => self.went(),
                    Some(false) => self.cancel(sel!(ideAgentStayedAway)),
                    None => {}
                }
                if moved.came {
                    (self.ivars().came)();
                }
            });
        }

        #[unsafe(method(ideAgentStayedAway))]
        fn stayed_away(&self) {
            guarded((), || {
                if let Some((away, _)) = &self.ivars().away
                    && (out_of_view(self) || !on_screen(self))
                {
                    away();
                }
            });
        }
    }
);

impl InViewWatch {
    fn watch_window(&self) {
        let mut observations = self.ivars().observations.borrow_mut();
        observations.clear();
        if let Some(window) = self.window() {
            let watch = Weak::from(self);
            *observations = observe_window_visibility(&window, move || {
                if let Some(watch) = watch.load() {
                    watch.check_soon();
                }
            });
        }
        self.check_soon();
    }

    /// AppKit may still be switching the selected window while posting the notification.
    fn check_soon(&self) {
        self.cancel(sel!(ideAgentCheckVisibility));
        self.schedule(sel!(ideAgentCheckVisibility), 0.0);
    }

    fn went(&self) {
        let Some((_, after)) = &self.ivars().away else { return };
        self.schedule(sel!(ideAgentStayedAway), *after);
    }

    fn schedule(&self, selector: objc2::runtime::Sel, after: f64) {
        // SAFETY: The selector takes no argument and returns nothing; the run loop keeps the watch until it fires.
        let _: () =
            unsafe { msg_send![self, performSelector: selector, withObject: None::<&AnyObject>, afterDelay: after] };
    }

    fn cancel(&self, selector: objc2::runtime::Sel) {
        // SAFETY: NSObject's class method, with the target, selector and argument the watch scheduled.
        let _: () = unsafe {
            msg_send![NSObject::class(), cancelPreviousPerformRequestsWithTarget: self, selector: selector, object: None::<&AnyObject>]
        };
    }
}

/// Puts a watch into `view` that runs `came` whenever `view` or a view around it comes into view or back onto the
/// screen, and `away` once it has stayed out of view or off the screen for `after`.
pub(crate) fn watch_view(view: &NSView, came: impl Fn() + 'static, away: Option<(Duration, Box<dyn Fn()>)>) {
    let mtm = MainThreadMarker::from(view);
    let watch = InViewWatch::alloc(mtm).set_ivars(Watch {
        came: Box::new(came),
        away: away.map(|(after, away)| (away, after.as_secs_f64())),
        shown: Cell::new(None),
        observations: RefCell::new(Vec::new()),
    });
    // SAFETY: NSView's initializer, called once on the newly allocated object.
    let watch: Retained<InViewWatch> = unsafe { msg_send![super(watch), init] };
    view.addSubview(&watch);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_covered_by_others_counts_as_away_and_comes_back_once_it_shows() {
        let shown = Some((true, true));
        assert_eq!(
            moved(shown, (true, false)),
            Moved {
                came: false,
                away: Some(true)
            },
            "covered, on another Space or behind the locked screen"
        );
        assert_eq!(
            moved(Some((true, false)), (true, true)),
            Moved {
                came: true,
                away: Some(false)
            }
        );
        assert_eq!(
            moved(Some((true, false)), (false, false)),
            Moved {
                came: false,
                away: None
            },
            "the time away runs on"
        );
        assert_eq!(
            moved(None, (true, false)),
            Moved {
                came: true,
                away: Some(true)
            },
            "a tab that opens behind other windows comes into view but counts as away"
        );
        assert_eq!(
            moved(shown, (false, false)),
            Moved {
                came: false,
                away: Some(true)
            }
        );
    }
}
