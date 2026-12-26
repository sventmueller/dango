//! Alerts, built in one place: the message, its explanation, the buttons in their order with what each one does, and
//! whether the alert runs on its own or as a sheet on a window (E101).

use dispatch2::MainThreadBound;
use ide_core::main_thread::{main_on_run_loop, marker};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSAlertStyle, NSApplication, NSButton, NSModalResponse,
    NSUserInterfaceItemIdentification, NSView, NSWindow,
};

use crate::util::{guarded, ns};

pub mod text;

/// What a button of an alert does besides answering it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Answers with its place; the first button takes Return, as AppKit gives it.
    Plain,
    /// Loses work or data, which AppKit shows on the button.
    Destructive,
    /// Cancels and takes Return from the first button, for a question whose safe answer is not to go on.
    CancelOnReturn,
    /// Cancels and answers Escape.
    CancelOnEscape,
}

/// An alert being built; `run_modal` or `sheet` shows it.
pub struct Alert {
    alert: Retained<NSAlert>,
    first: Option<Retained<NSButton>>,
}

impl Alert {
    pub fn new(mtm: MainThreadMarker, message: &str) -> Alert {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&ns(message));
        Alert { alert, first: None }
    }

    pub fn warning(self) -> Alert {
        self.alert.setAlertStyle(NSAlertStyle::Warning);
        self
    }

    /// The alert of something that can do harm, such as a secret about to leave the computer.
    pub fn critical(self) -> Alert {
        self.alert.setAlertStyle(NSAlertStyle::Critical);
        self
    }

    pub fn informative(self, text: &str) -> Alert {
        self.alert.setInformativeText(&ns(text));
        self
    }

    pub fn accessory(self, view: &NSView) -> Alert {
        self.alert.setAccessoryView(Some(view));
        self
    }

    /// Gives `view`, part of the accessory, the keyboard focus when the alert shows.
    pub fn focus(self, view: &NSView) -> Alert {
        self.alert.window().setInitialFirstResponder(Some(view));
        self
    }

    /// Buttons keep the order they are added in.
    pub fn button(mut self, title: &str, role: Role) -> Alert {
        let button = self.alert.addButtonWithTitle(&ns(title));
        match role {
            Role::Plain => {}
            Role::Destructive => button.setHasDestructiveAction(true),
            Role::CancelOnReturn => {
                button.setKeyEquivalent(&ns("\r"));
                if let Some(first) = &self.first {
                    first.setKeyEquivalent(&ns(""));
                }
            }
            Role::CancelOnEscape => button.setKeyEquivalent(&ns("\u{1b}")),
        }
        if self.first.is_none() {
            self.first = Some(button);
        }
        self
    }

    /// The alert, for what the builder does not cover, such as laying it out before it shows.
    pub fn ns(&self) -> &NSAlert {
        &self.alert
    }

    /// Shows the alert in a window of its own and waits for the answer: `NSAlertFirstButtonReturn` and on for the
    /// buttons in their order.
    pub fn run_modal(self) -> NSModalResponse {
        self.alert.runModal()
    }

    /// `run_modal` from the run loop's next turn, for what a callback of the main dispatch queue has to ask: inside it
    /// the alert would hold up every other callback until it is answered.
    pub fn run_later(self, then: impl FnOnce(NSModalResponse) + 'static) {
        let mtm = self.alert.mtm();
        let waiting = MainThreadBound::new((self, then), mtm);
        main_on_run_loop(move || {
            if let Some(mtm) = marker() {
                let (alert, then) = waiting.into_inner(mtm);
                then(alert.run_modal());
            }
        });
    }

    /// Shows the alert as a sheet on `window`; `then` gets the answer, as `run_modal` gives it.
    pub fn sheet(self, window: &NSWindow, then: impl FnOnce(NSModalResponse) + 'static) {
        let then = std::cell::Cell::new(Some(then));
        let handler = block2::RcBlock::new(move |response: NSModalResponse| {
            guarded((), || {
                if let Some(then) = then.take() {
                    then(response);
                }
            });
        });
        self.alert
            .beginSheetModalForWindow_completionHandler(window, Some(&handler));
    }
}

/// Whether `response`, the answer to an alert, is its first button.
pub fn first(response: NSModalResponse) -> bool {
    response == NSAlertFirstButtonReturn
}

/// Shows a warning that says `message` and `detail`, without waiting for OK.
pub fn warn(mtm: MainThreadMarker, message: &str, detail: &str) {
    Alert::new(mtm, message).warning().informative(detail).run_later(|_| {});
}

/// Warns with `message` and `detail` without waiting for the answer, on the front window where there is one; not while
/// the warning called `id` still shows, so that what fails again and again asks for one click.
pub fn notice(mtm: MainThreadMarker, id: &str, message: &str, detail: &str) {
    if shows(mtm, id) {
        return;
    }
    let (id, message, detail) = (id.to_owned(), message.to_owned(), detail.to_owned());
    main_on_run_loop(move || {
        if let Some(mtm) = marker()
            && !shows(mtm, &id)
        {
            show_notice(mtm, &id, &message, &detail);
        }
    });
}

/// Whether the warning called `id` is on screen.
fn shows(mtm: MainThreadMarker, id: &str) -> bool {
    NSApplication::sharedApplication(mtm).windows().iter().any(|window| {
        window.isVisible()
            && window
                .identifier()
                .is_some_and(|identifier| identifier.to_string() == id)
    })
}

fn show_notice(mtm: MainThreadMarker, id: &str, message: &str, detail: &str) {
    let app = NSApplication::sharedApplication(mtm);
    let alert = Alert::new(mtm, message).warning().informative(detail);
    alert.ns().window().setIdentifier(Some(&ns(id)));
    let front = app.keyWindow().or_else(|| app.mainWindow());
    let front = front.map(|window| window.sheetParent().unwrap_or(window));
    match front.filter(|window| crate::util::window_in_front(window)) {
        Some(window) => alert.sheet(&window, |_| {}),
        None => drop(alert.run_modal()),
    }
}

/// Asks with a warning whether to do `action`, which `message` and `detail` describe, or cancel; whether the user
/// chose `action`.
pub fn confirm(mtm: MainThreadMarker, message: &str, detail: &str, action: &str) -> bool {
    first(
        Alert::new(mtm, message)
            .warning()
            .informative(detail)
            .button(action, Role::Plain)
            .button(splat_i18n::t("Abbrechen"), Role::Plain)
            .run_modal(),
    )
}

/// Asks in a sheet on `window` before something is deleted for good; the destructive button is not the default, Return
/// cancels. `then` runs when the user chose `action`.
pub fn confirm_delete(window: &NSWindow, message: &str, info: &str, action: &str, then: impl FnOnce() + 'static) {
    Alert::new(window.mtm(), message)
        .warning()
        .informative(info)
        .button(action, Role::Destructive)
        .button(splat_i18n::t("Abbrechen"), Role::CancelOnReturn)
        .sheet(window, move |response| {
            if first(response) {
                then();
            }
        });
}
