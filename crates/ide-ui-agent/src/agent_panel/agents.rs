//! The panel's "+ Neue Sitzung" and its empty state: the agents a session can start with now, and the way to the
//! settings' Agents tab, where agents are installed and managed (E58).

use std::cell::RefCell;

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{NSButton, NSColor, NSMenu, NSMenuItem, NSStackView, NSView};
use objc2_foundation::{NSObject, NSObjectProtocol, NSPoint};
use splat_i18n::t;

use crate::{AcpAgent, Agent};
use ide_ui_common::util::{guarded, item, set_action};
use ide_ui_common::workspace_host::Workspace;

/// Agents installed from the registry that the "new session" menu offers, by its tags.
#[derive(Default)]
pub(super) struct OfferedAgents {
    offered: RefCell<Vec<String>>,
}

pub(crate) struct TargetIvars {
    controller: Workspace,
    /// The state that holds the offered agents.
    agents: std::rc::Weak<crate::State>,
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
                if let Some(view) = sender {
                    let menu = session_menu(self);
                    let below = NSPoint::new(0.0, view.frame().size.height + 4.0);
                    menu.popUpMenuPositioningItem_atLocation_inView(None, below, Some(view));
                }
            });
        }

        #[unsafe(method(ideAgentsOpen:))]
        fn open(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let id = self
                    .with_offered(|o| usize::try_from(tag(sender)).ok().and_then(|n| o.borrow().get(n).cloned()))
                    .flatten();
                if let (Some(controller), Some(agent)) = (self.ivars().controller.load(), id.and_then(|id| AcpAgent::find(&id))) {
                    crate::open_agent(&controller, Agent::Acp(agent), None);
                }
            });
        }

        #[unsafe(method(ideAgentsManage:))]
        fn manage(&self, _sender: Option<&AnyObject>) {
            guarded((), || crate::host::host().show_agents_settings(self.mtm()));
        }
    }
);

impl Target {
    fn with_offered<R>(&self, f: impl FnOnce(&RefCell<Vec<String>>) -> R) -> Option<R> {
        let state = self.ivars().agents.upgrade()?;
        Some(f(&state.agent_panels.offered_agents.offered))
    }
}

fn tag(sender: Option<&AnyObject>) -> isize {
    // SAFETY: Every sender of these actions is a menu item, which answers `tag`.
    sender.map_or(-1, |s| unsafe { msg_send![s, tag] })
}

/// The panel's way to start a session.
pub(super) struct Agents {
    target: Retained<Target>,
    mtm: MainThreadMarker,
}

impl Agents {
    pub(super) fn new(controller: &Workspace, state: &std::rc::Rc<crate::State>) -> Agents {
        let mtm = controller.mtm();
        let this = Target::alloc(mtm).set_ivars(TargetIvars {
            controller: *controller,
            agents: std::rc::Rc::downgrade(state),
        });
        // SAFETY: NSObject's initializer, called once on the newly allocated object.
        let target: Retained<Target> = unsafe { msg_send![super(this), init] };
        Agents { target, mtm }
    }

    /// The button that opens a new session, with the choice of agent.
    pub(super) fn new_session_button(&self) -> Retained<NSButton> {
        let button =
            ide_ui_common::util::borderless_button(self.mtm, t("+ Neue Sitzung"), None, sel!(ideAgentsNewSession:));
        set_action(&button, &self.target, sel!(ideAgentsNewSession:));
        ide_ui_common::ui_size::set_font(&button, &crate::style::small());
        button.setContentTintColor(Some(&NSColor::linkColor()));
        button
    }

    /// What the panel shows while the folder has no session, with the way to start one.
    pub(super) fn empty_state(&self) -> Retained<NSStackView> {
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

/// Whether Claude's own program is there; while the login shell's environment is still read, it counts as there.
fn claude_usable() -> bool {
    ide_ui_common::workspace_host::try_environment(std::time::Duration::ZERO)
        .is_none_or(|env| crate::claude_program(&env).is_some())
}

/// The agents a session can start with now: Claude, the own agent once it has a model, the presets that are ready
/// and the agents installed from the registry; then the way to the settings that install the others.
fn session_menu(target: &Target) -> Retained<NSMenu> {
    let mtm = target.mtm();
    let menu = NSMenu::new(mtm);
    if claude_usable() {
        menu.addItem(&item(mtm, "Claude", Some(sel!(ideNewClaudeThread:)), ""));
    }
    #[cfg(feature = "own-agent")]
    if crate::own_agent::default_choice().is_some() {
        menu.addItem(&item(mtm, t("Eigener Agent"), Some(sel!(ideNewOwnThread:)), ""));
    }
    for (n, (agent, _)) in crate::preset_agents().into_iter().enumerate() {
        if agent.offered() && crate::installed(&agent) {
            let entry = item(mtm, agent.name(), Some(sel!(ideNewAcpThread:)), "");
            entry.setTag(isize::try_from(n).unwrap_or(-1));
            menu.addItem(&entry);
        }
    }
    let installed: Vec<(String, String)> = AcpAgent::installed_entries()
        .into_iter()
        .map(|agent| (agent.id().to_string(), agent.name().to_string()))
        .collect();
    for (n, (_, name)) in installed.iter().enumerate() {
        let entry = item(mtm, name, Some(sel!(ideAgentsOpen:)), "");
        ide_ui_common::util::set_target(&entry, target);
        entry.setTag(isize::try_from(n).unwrap_or(-1));
        menu.addItem(&entry);
    }
    target.with_offered(|o| *o.borrow_mut() = installed.into_iter().map(|(id, _)| id).collect());
    if menu.numberOfItems() > 0 {
        menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    let manage = item(mtm, t("Agenten verwalten …"), Some(sel!(ideAgentsManage:)), "");
    ide_ui_common::util::set_target(&manage, target);
    menu.addItem(&manage);
    menu
}

#[cfg(feature = "selftest")]
mod selftest_probe;
