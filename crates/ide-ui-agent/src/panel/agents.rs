//! The panel's "+ Neue Sitzung" and its empty state: the agents a session can start with now, and the way to the
//! settings' Agents tab, where agents are installed and managed (E58).

use std::cell::RefCell;
use std::rc::Weak;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSStackView, NSTextField, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint};
use splat_i18n::t;

use super::PanelOwner;
use ide_ui_common::build::{self, tag_of};
use ide_ui_common::paint;
use ide_ui_common::util::{guarded, set_action};
use ide_ui_common::workspace_host::Workspace;

pub(crate) struct TargetIvars {
    controller: Workspace,
    owner: Weak<dyn PanelOwner>,
    /// The agents from the registry that the menu offered last, by its tags.
    offered: RefCell<Vec<String>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Target` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentsTarget"]
    #[ivars = TargetIvars]
    pub(crate) struct Target;

    unsafe impl NSObjectProtocol for Target {}

    impl Target {
        #[unsafe(method(ideAgentsNewSession:))]
        fn new_session(&self, sender: Option<&NSView>) {
            guarded((), || {
                if let (Some(view), Some(owner)) = (sender, self.ivars().owner.upgrade()) {
                    let menu = owner.session_menu(self);
                    let below = NSPoint::new(0.0, view.frame().size.height + 4.0);
                    menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(view));
                }
            });
        }

        #[unsafe(method(ideAgentsOpen:))]
        fn open(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let id = usize::try_from(tag_of(sender)).ok().and_then(|n| self.ivars().offered.borrow().get(n).cloned());
                if let (Some(owner), Some(controller), Some(id)) =
                    (self.ivars().owner.upgrade(), self.ivars().controller.load(), id)
                {
                    owner.open_new(&controller, &id);
                }
            });
        }

        #[unsafe(method(ideAgentsStopLed:))]
        fn stop_led(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(owner) = self.ivars().owner.upgrade() {
                    owner.stop_led();
                }
            });
        }

        #[unsafe(method(ideAgentsManage:))]
        fn manage(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(owner) = self.ivars().owner.upgrade() {
                    owner.manage_agents(self.mtm());
                }
            });
        }
    }
);

impl Target {
    /// Notes the agents `ids` as those the menu offers under the tags of their places.
    pub(crate) fn offer(&self, ids: Vec<String>) {
        *self.ivars().offered.borrow_mut() = ids;
    }
}

/// The panel's way to start a session.
pub(crate) struct Agents {
    target: Retained<Target>,
    mtm: MainThreadMarker,
    /// How many agents work for others, beside the button that stops them; hidden while none does.
    led: Retained<NSStackView>,
    led_count: Retained<NSTextField>,
}

impl Agents {
    pub(crate) fn new(controller: &Workspace, owner: Weak<dyn PanelOwner>) -> Agents {
        let mtm = controller.mtm();
        let this = Target::alloc(mtm).set_ivars(TargetIvars {
            controller: *controller,
            owner,
            offered: RefCell::default(),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        let led_count = super::rows::small_label(mtm, "");
        let stop = build::small_button(mtm, t("Alle stoppen"), &target, sel!(ideAgentsStopLed:));
        let led = build::row(mtm, 6.0, &[&led_count, &build::spacer(mtm), &stop]);
        led.setHidden(true);
        Agents {
            target,
            mtm,
            led,
            led_count,
        }
    }

    pub(crate) fn led(&self) -> &NSStackView {
        &self.led
    }

    /// Shows `count`, or hides the row.
    pub(crate) fn show_led(&self, count: Option<String>) {
        self.led.setHidden(count.is_none());
        if let Some(count) = count {
            self.led_count.setStringValue(&ide_ui_common::util::ns(&count));
        }
    }

    /// The button that opens a new session, with the choice of agent.
    pub(crate) fn new_session_button(&self) -> Retained<NSButton> {
        let button =
            ide_ui_common::util::borderless_button(self.mtm, t("+ Neue Sitzung"), None, sel!(ideAgentsNewSession:));
        set_action(&button, &self.target, sel!(ideAgentsNewSession:));
        ide_ui_common::ui_size::set_font(&button, &crate::style::small());
        button.setContentTintColor(Some(&paint::link()));
        button
    }

    /// What the panel shows while the folder has no session, with the way to start one.
    pub(crate) fn empty_state(&self) -> Retained<NSStackView> {
        let target: &AnyObject = &self.target;
        ide_ui_common::panel::empty_state(
            self.mtm,
            ide_ui_common::panel::EmptyState {
                symbol: "sparkles",
                title: t("Noch keine Sitzung"),
                detail: t("Hier erscheinen die Sitzungen der Agenten in diesem Ordner."),
                width: ide_ui_common::style::EXPLANATION_WIDTH,
                semibold: false,
                button: Some(ide_ui_common::panel::EmptyButton::Link {
                    title: t("Neue Sitzung"),
                    target: Some(target),
                    action: sel!(ideAgentsNewSession:),
                }),
            },
        )
    }
}

#[cfg(feature = "selftest")]
mod selftest_probe;
