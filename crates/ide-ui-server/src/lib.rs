//! The server app's menu bar item (docs/phase-22.md, E287): a symbol at the top right whose menu, on either click,
//! shows how the server is doing and offers to open the app or its settings, to restart the server and to quit it.
//! Quitting the app leaves the server running; only this menu ends it, and it asks first while work runs (E287). What
//! the items do is the [`Host`]'s business.

use std::rc::Rc;

use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::util::{guarded, item, ns, separator, symbol};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlertSecondButtonReturn, NSApplication, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::{t, tf};

/// What ending the server would stop, by name: agent sessions at work, agents in front of terminals, running orders.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Running {
    pub names: Vec<String>,
    /// Part of the server did not say in time what runs in it, so more may run.
    pub unknown: bool,
}

/// What the menu's items do, and what it says about the server.
pub trait Host {
    /// The product's name, as the items name the app.
    fn app_name(&self) -> String;
    /// One line on the server's state, such as how many clients are connected.
    fn state(&self) -> String;
    fn open_app(&self);
    fn open_settings(&self);
    /// What ending the server would stop.
    fn running(&self) -> Running;
    /// Ends the server and starts it anew; the menu asked first if work runs.
    fn restart(&self);
    /// Ends the server; the menu asked first if work runs.
    fn quit(&self);
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum End {
    Restart,
    Quit,
}

/// Whether ending the server may go on: nothing runs for certain, or `ask`, given what runs, hears the user end it
/// anyway.
fn may_end(host: &dyn Host, ask: impl FnOnce(&Running) -> bool) -> bool {
    let running = host.running();
    (running.names.is_empty() && !running.unknown) || ask(&running)
}

/// The question before ending the server while `running` works, worded as the app asks before quitting; Return keeps
/// the server running (HIG, E101).
fn question(mtm: MainThreadMarker, running: &Running, end: End) -> Alert {
    let (message, effect, action) = match end {
        End::Quit => (
            t("Beenden, während Agenten noch arbeiten?"),
            t("Beenden stoppt ihre Züge und Hintergrundprozesse."),
            t("Beenden"),
        ),
        End::Restart => (
            t("Server neu starten, während Agenten noch arbeiten?"),
            t("Neu starten stoppt ihre Züge und Hintergrundprozesse."),
            t("Neu starten"),
        ),
    };
    Alert::new(mtm, message)
        .warning()
        .informative(&format!("{}\n{effect}", still(running)))
        // NSAlert gives a first button titled Cancel the Escape key instead of Return, which leaves no default button.
        .button(t("Abbrechen"), Role::CancelOnReturn)
        .button(action, Role::Destructive)
}

/// The lines of the question that say what still runs.
fn still(running: &Running) -> String {
    let mut lines = Vec::new();
    if !running.names.is_empty() {
        lines.push(tf("Läuft noch: {}", &[&running.names.join(", ")]));
    }
    if running.unknown {
        lines.push(t("Was alles im Server läuft, lässt sich gerade nicht feststellen.").to_string());
    }
    lines.join("\n")
}

/// Whether the user lets `end` go on, asked in front of every app, as the server has no window of its own.
fn confirmed(mtm: MainThreadMarker, host: &dyn Host, end: End) -> bool {
    may_end(host, |running| {
        NSApplication::sharedApplication(mtm).activate();
        question(mtm, running, end).run_modal() == NSAlertSecondButtonReturn
    })
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Target` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEServerMenuTarget"]
    #[ivars = Rc<dyn Host>]
    struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(openApp:))]
        fn open_app(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ivars().open_app());
        }

        #[unsafe(method(openSettings:))]
        fn open_settings(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.ivars().open_settings());
        }

        #[unsafe(method(restart:))]
        fn restart(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if confirmed(self.mtm(), &**self.ivars(), End::Restart) {
                    self.ivars().restart();
                }
            });
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if confirmed(self.mtm(), &**self.ivars(), End::Quit) {
                    self.ivars().quit();
                }
            });
        }
    }
);

impl Target {
    fn new(mtm: MainThreadMarker, host: Rc<dyn Host>) -> Retained<Target> {
        let this = Target::alloc(mtm).set_ivars(host);
        // SAFETY: `init` is NSObject's designated initializer and the ivars are set.
        unsafe { msg_send![super(this), init] }
    }
}

/// The menu bar item, which stays as long as this lives.
pub struct MenuBar {
    item: Retained<NSStatusItem>,
    state: Retained<NSMenuItem>,
    target: Retained<Target>,
}

impl MenuBar {
    /// Puts the item into the menu bar.
    pub fn new(mtm: MainThreadMarker, host: Rc<dyn Host>) -> MenuBar {
        let target = Target::new(mtm, Rc::clone(&host));
        let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        let name = host.app_name();
        if let Some(button) = item.button(mtm) {
            let image = symbol("server.rack", &tf("{} Server", &[&name]));
            if let Some(image) = &image {
                image.setTemplate(true);
            }
            button.setImage(image.as_deref());
            button.setToolTip(Some(&ns(&tf("{} Server", &[&name]))));
        }
        let state = item_for(mtm, &host.state(), None, &target);
        state.setEnabled(false);
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        for entry in [
            state.clone(),
            separator(mtm),
            item_for(mtm, &tf("{} öffnen", &[&name]), Some(sel!(openApp:)), &target),
            item_for(mtm, t("Einstellungen …"), Some(sel!(openSettings:)), &target),
            separator(mtm),
            item_for(mtm, t("Server neu starten"), Some(sel!(restart:)), &target),
            item_for(mtm, &tf("{} Server beenden", &[&name]), Some(sel!(quit:)), &target),
        ] {
            menu.addItem(&entry);
        }
        item.setMenu(Some(&menu));
        MenuBar { item, state, target }
    }

    pub fn refresh(&self) {
        self.state.setTitle(&ns(&self.target.ivars().state()));
    }

    /// The item, for self-tests that look at it.
    pub fn status_item(&self) -> &NSStatusItem {
        &self.item
    }
}

fn item_for(
    mtm: MainThreadMarker,
    title: &str,
    action: Option<objc2::runtime::Sel>,
    target: &Target,
) -> Retained<NSMenuItem> {
    let entry = item(mtm, title, action, "");
    // SAFETY: The target lives as long as the menu bar item, which owns the menu.
    unsafe { entry.setTarget(Some(target)) };
    entry
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct Working(Running);

    impl Host for Working {
        fn app_name(&self) -> String {
            "Dango".into()
        }
        fn state(&self) -> String {
            String::new()
        }
        fn open_app(&self) {}
        fn open_settings(&self) {}
        fn running(&self) -> Running {
            self.0.clone()
        }
        fn restart(&self) {}
        fn quit(&self) {}
    }

    #[test]
    fn the_menu_asks_exactly_when_work_runs() {
        let asked = Cell::new(0);
        let ask = |answer: bool| {
            let asked = &asked;
            move |running: &Running| {
                assert!(!still(running).is_empty());
                asked.set(asked.get() + 1);
                answer
            }
        };
        assert!(
            may_end(&Working(Running::default()), ask(false)),
            "nothing runs, so it ends"
        );
        assert_eq!(asked.get(), 0, "and nobody is asked");
        let busy = Working(Running {
            names: vec!["Claude Code".into(), "CSV export".into()],
            unknown: false,
        });
        assert!(!may_end(&busy, ask(false)), "the user keeps it running");
        assert!(may_end(&busy, ask(true)), "the user ends it anyway");
        assert_eq!(asked.get(), 2);
        let unsure = Working(Running {
            names: Vec::new(),
            unknown: true,
        });
        assert!(!may_end(&unsure, ask(false)), "no answer is not idle (E454)");
        assert_eq!(asked.get(), 3);
    }
}
