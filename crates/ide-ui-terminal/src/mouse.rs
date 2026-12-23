//! The mouse: selecting text, reporting to programs that asked for the mouse, the wheel, and ⌘-click on links.
//!
//! ⌥ held keeps the mouse with the terminal while a program has it, so text can still be selected; ⌥-drag selects a
//! rectangle, and ⌘⌥-drag does while a program has the mouse. A double click selects what smart selection recognises,
//! else a word.

mod model;
mod pointer;
mod selecting;

use ide_terminal::input::MouseTracking;
use ide_terminal::{CellSide, MouseAction, MouseButton, MouseEvent, Point, Scroll, SelectionKind};
use objc2::DefinedClass;
use objc2_app_kit::{NSEvent, NSEventModifierFlags};
use objc2_foundation::NSPoint;

use self::model::{Drag, Held, Press, Spot, Told, Wheel};
use self::pointer::Pointer;
use self::selecting::Selecting;
use super::view::TerminalView;
use crate::input::modifiers;

/// The mouse in a terminal view.
#[derive(Default)]
pub(crate) struct MouseState {
    selecting: Selecting,
    told: Told,
    wheel: Wheel,
    pointer: Pointer,
}

fn held(flags: NSEventModifierFlags) -> Held {
    Held {
        shift: flags.contains(NSEventModifierFlags::Shift),
        option: flags.contains(NSEventModifierFlags::Option),
        command: flags.contains(NSEventModifierFlags::Command),
    }
}

fn spot(view: &TerminalView, event: &NSEvent) -> Option<Spot> {
    spot_at(view, view.convertPoint_fromView(event.locationInWindow(), None))
}

fn spot_at(view: &TerminalView, location: NSPoint) -> Option<Spot> {
    let location = view.ivars().view3d.flat_location(view, location)?;
    let size = view.ivars().grid.size()?;
    let m = view.metrics();
    Some(Spot::at(
        m.position(location.x, location.y),
        (usize::from(size.columns), usize::from(size.lines)),
        m.cell_height,
    ))
}

/// Whether the program asked for the mouse.
fn program_takes_mouse(view: &TerminalView) -> bool {
    view.with_session(|session| session.input_modes().mouse != MouseTracking::Off)
        .unwrap_or(false)
}

/// Selects what a recogniser of smart selection finds at `point`; whether one did.
fn select_smart(view: &TerminalView, point: Point) -> bool {
    let range = {
        let Some(screen) = view.ivars().screen.snapshot() else {
            return false;
        };
        crate::smart::range_at(&screen.rows, point)
    };
    let Some((first, last)) = range else { return false };
    view.with_session(|session| {
        session.select(SelectionKind::Simple, first, CellSide::Left);
        session.extend_selection(last, CellSide::Right);
    });
    true
}

fn report(view: &TerminalView, action: MouseAction, point: Point, event: &NSEvent) {
    let report = MouseEvent {
        action,
        line: point.line,
        column: point.column,
        modifiers: modifiers(event.modifierFlags()),
    };
    view.with_session(|session| session.mouse(&report));
}

impl MouseState {
    pub(crate) fn mouse_down(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal mouse down"));
        if let Some(window) = view.window() {
            window.makeFirstResponder(Some(view));
        }
        let Some(spot) = spot(view, event) else { return };
        let held = held(event.modifierFlags());
        if held.opens() && self.pointer.open(view, spot.point) {
            return;
        }
        let takes_mouse = || program_takes_mouse(view);
        let selected = || view.ivars().process.selected_text().is_some();
        let drag = match Press::of(event.clickCount(), held, takes_mouse, selected) {
            Press::Report => {
                report(view, MouseAction::Press(MouseButton::Left), spot.point, event);
                self.told.pressed(MouseButton::Left);
                self.told.moved(spot.point);
                return;
            }
            Press::Select(kind) => {
                if kind != SelectionKind::Word || !select_smart(view, spot.point) {
                    view.with_session(|session| session.select(kind, spot.point, spot.side));
                }
                Drag::new(spot, kind, true)
            }
            Press::Extend => {
                view.with_session(|session| session.extend_selection(spot.point, spot.side));
                Drag::new(spot, SelectionKind::Simple, true)
            }
            Press::Begin(kind) => {
                view.with_session(ide_terminal::Session::clear_selection);
                Drag::new(spot, kind, false)
            }
        };
        self.selecting.begin(drag);
        view.ivars().screen.refresh_interactive(view);
    }

    pub(crate) fn mouse_dragged(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal selection drag"));
        let Some(spot) = spot(view, event) else { return };
        if let Some(button) = self.told.held() {
            if self.told.moved(spot.point) {
                report(view, MouseAction::Move(Some(button)), spot.point, event);
            }
            return;
        }
        self.selecting.reach(view, spot);
    }

    pub(crate) fn mouse_up(&self, view: &TerminalView, event: &NSEvent) {
        let drag = self.selecting.end();
        let selected = drag.is_some();
        let plain = !event
            .modifierFlags()
            .intersects(NSEventModifierFlags::DeviceIndependentFlagsMask);
        if let Some(drag) = drag
            && !drag.started
            && plain
            && event.clickCount() == 1
        {
            crate::blocks::Blocks::click_in_prompt(view, drag.origin);
        }
        if selected && crate::host::settings_host().config().terminal.copy_on_select {
            view.ivars().process.copy_selection();
        }
        if let Some(button) = self.told.released()
            && let Some(spot) = spot(view, event)
        {
            report(view, MouseAction::Release(button), spot.point, event);
        }
        view.ivars().field.pass_keys(view);
    }

    /// Whether a button is held in the view, for a selection or for the program.
    pub(crate) fn held(&self) -> bool {
        self.selecting.active() || self.told.held().is_some()
    }

    /// Ends what runs on its own, as the view goes.
    pub(crate) fn stop(&self) {
        self.selecting.stop_scrolling();
    }

    /// The right, middle and side buttons; whether the program took the event, else the right button opens the menu.
    pub(crate) fn other_button(&self, view: &TerminalView, event: &NSEvent, down: bool) -> bool {
        let button = match event.buttonNumber() {
            1 => MouseButton::Right,
            2 => MouseButton::Middle,
            3 => MouseButton::Back,
            4 => MouseButton::Forward,
            _ => return false,
        };
        let Some(spot) = spot(view, event) else { return false };
        if down {
            if held(event.modifierFlags()).option || !program_takes_mouse(view) {
                return false;
            }
            report(view, MouseAction::Press(button), spot.point, event);
            self.told.pressed(button);
            return true;
        }
        if self.told.held() != Some(button) {
            return false;
        }
        self.told.released();
        report(view, MouseAction::Release(button), spot.point, event);
        true
    }

    /// Movement, reported to a program that follows the mouse whenever it enters another cell.
    pub(crate) fn mouse_moved(&self, view: &TerminalView, event: &NSEvent) {
        self.update_pointer(view, event.modifierFlags(), Some(event.locationInWindow()));
        if held(event.modifierFlags()).option {
            return;
        }
        let Some(spot) = spot(view, event) else { return };
        if self.told.moved(spot.point) {
            report(view, MouseAction::Move(self.told.held()), spot.point, event);
        }
    }

    /// The wheel and trackpad: the history, or the program when it takes the mouse or shows the alternate screen.
    pub(crate) fn scroll_wheel(&self, view: &TerminalView, event: &NSEvent) {
        let _interval = ide_core::signpost::begin(ide_core::signpost::name!("terminal scroll wheel"));
        let delta = event.scrollingDeltaY();
        let whole = self.wheel.turn(if event.hasPreciseScrollingDeltas() {
            delta / view.metrics().cell_height
        } else {
            delta
        });
        if whole == 0 {
            return;
        }
        let Some(spot) = spot(view, event) else { return };
        let flags = event.modifierFlags();
        view.with_session(|session| {
            if flags.contains(NSEventModifierFlags::Option) {
                session.scroll(Scroll::Lines(whole));
            } else {
                session.wheel(whole, spot.point, modifiers(flags));
            }
        });
        view.ivars().screen.refresh_interactive(view);
    }

    /// Shows the pointer that fits what is under it with `flags` held; `seen` is its place in the window when the event
    /// has one, which a key event has not.
    pub(crate) fn update_pointer(&self, view: &TerminalView, flags: NSEventModifierFlags, seen: Option<NSPoint>) {
        self.pointer.update(view, flags, seen);
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
#[cfg(feature = "selftest")]
pub(crate) use pointer::{hand, link_target};
