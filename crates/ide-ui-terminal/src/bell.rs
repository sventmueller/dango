//! The bell of a terminal view: a flash of the view where the user sees it, else the system's sound.

mod model;

use std::time::Instant;

use objc2::DefinedClass;
use objc2_app_kit::{NSBeep, NSWorkspace};

pub(crate) use self::model::Bell;
use self::model::{FLASH, Ring};
use crate::Change;
use crate::view::TerminalView;
use ide_ui_common::util::main_after;

/// The program in `view` rang the bell.
pub(crate) fn ring(view: &TerminalView) {
    let visible = !view.isHiddenOrHasHiddenAncestor() && view.window().is_some_and(|w| w.isKeyWindow());
    let reduce_motion = NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
    if !visible {
        crate::host::events_host().changed(view.id(), Change::Bell);
    }
    match view.ivars().bell.ring(Instant::now(), visible, reduce_motion) {
        Ring::Ignore => return,
        Ring::Beep => return NSBeep(),
        Ring::Flash => {}
    }
    view.ivars().screen.repaint(view);
    let id = view.id();
    main_after(FLASH, move || {
        if let Some(view) = crate::find(id) {
            view.ivars().screen.repaint(&view);
        }
    });
}
