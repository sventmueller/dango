//! What the list does with a server's workspaces (docs/phase-25.md, E388): making a workspace, trusting and removing one, and what the list says while there is no server or no workspace (E387).

use ide_companion::{Action, CAN_REMOVE, CAN_TRUST, Detail, Device, Host, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::{ClassType, DefinedClass, MainThreadOnly};
use objc2_foundation::{NSIndexPath, NSInteger};
use objc2_ui_kit::{
    NSIndexPathUIKitAdditions, UIContentUnavailableConfiguration, UIContextMenuConfiguration, UIViewController,
};
use splat_i18n::{t, tf};

use super::WorkspacesController;
use crate::appearance::ns;
use crate::direct::route::Route;
use crate::screen;

impl WorkspacesController {
    /// The server of section `section`, an empty one for the section of what needs the user.
    pub(super) fn host(&self, section: NSInteger) -> Host {
        let index = usize::try_from(section)
            .ok()
            .and_then(|section| section.checked_sub(self.offset()));
        (index.and_then(|index| self.ivars().hosts.borrow().get(index).cloned())).unwrap_or_default()
    }

    /// Below a server's section: that it does not answer, else that it has no workspace yet.
    pub(super) fn footer_text(&self, section: NSInteger) -> Option<&'static str> {
        let (_, workspaces) = self.group(section)?;
        let host = self.host(section);
        let only_listed = workspaces.first().and_then(|shown| Route::to(&shown.id).only_listed());
        let demo = self.ivars().demo;
        let silent = (host.prefix.as_deref()).is_some_and(|prefix| {
            !demo
                && match self.device(section) {
                    // A Linux server writes nothing to iCloud; whether it answers is whether its last direct read reached it.
                    Device::Linux => Route::of_prefix(prefix).silent(),
                    Device::Mac => matches!(crate::mac_reach::reachable(self.mtm(), prefix), Some((false, _))),
                }
        });
        match self.device(section) {
            Device::Linux if silent => (host.prefix.as_deref()).map(|prefix| Route::of_prefix(prefix).why_silent()),
            Device::Linux if only_listed.is_some() => only_listed,
            Device::Mac if silent => Some(t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?")),
            _ if workspaces.is_empty() => Some(t("Noch kein Arbeitsbereich")),
            _ => None,
        }
    }

    /// Covers the list while no server is known with the way to pair one; a Mac with Dango connects itself.
    pub(super) fn show_empty(&self) {
        let vc = self.as_super().as_super();
        if !self.ivars().groups.borrow().is_empty() {
            return screen::clear(vc);
        }
        let mtm = self.mtm();
        let state = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
        state.setImage(crate::appearance::image("server.rack", 44.0).as_deref());
        state.setText(Some(&ns(t("Noch kein Server verbunden"))));
        state.setSecondaryText(Some(&ns(&tf(
            "Ein Mac mit {} verbindet sich von selbst, sobald dort unter Einstellungen > Allgemein „Mit der iPhone-App verbinden“ eingeschaltet ist. Einen Linux-Server koppelst du hier.",
            &[ide_product::NAME],
        ))));
        let button = state.button();
        button.setTitle(Some(&ns(t("Server koppeln …"))));
        state.setButton(&button);
        let weak = Weak::from(self);
        state
            .buttonProperties()
            .setPrimaryAction(Some(&screen::action(mtm, "", None, move || {
                if let Some(this) = weak.load() {
                    crate::direct::screen::ask_address(this.as_super().as_super());
                }
            })));
        vc.setContentUnavailableConfiguration(Some(objc2::runtime::ProtocolObject::from_ref(&*state)));
    }

    /// Starts making a workspace on the server of section `section`.
    pub(super) fn create_in(&self, section: NSInteger) {
        let Some(target) = self.host(section).target() else {
            return;
        };
        let server = crate::create::Server {
            target,
            demo: self.ivars().demo,
        };
        crate::create::start(self.as_super().as_super(), server);
    }

    /// The context menu of a workspace on a server that trusts and removes workspaces.
    pub(super) fn menu_of(&self, path: &NSIndexPath) -> Option<Retained<UIContextMenuConfiguration>> {
        let workspace = self.workspace(path).filter(|workspace| workspace.remote.is_none())?;
        let host = self.host(path.section());
        let mtm = self.mtm();
        let mut actions = Vec::new();
        if !workspace.runs() && host.can(CAN_TRUST) {
            let (weak, shown) = (Weak::from(self), workspace.clone());
            actions.push(screen::action(
                mtm,
                t("Vertrauen …"),
                Some("checkmark.shield"),
                move || {
                    if let Some(this) = weak.load() {
                        ask_trust(this.as_super().as_super(), &shown, this.ivars().demo);
                    }
                },
            ));
        }
        if host.can(CAN_REMOVE) {
            let (weak, shown) = (Weak::from(self), workspace);
            actions.push(screen::destructive(
                mtm,
                t("Arbeitsbereich entfernen"),
                "minus.circle",
                move || {
                    if let Some(this) = weak.load() {
                        this.ask_remove(&shown);
                    }
                },
            ));
        }
        screen::menu(mtm, actions)
    }

    /// Whether the server of `workspace` trusts its folder when the iPhone asks, as the list's menu offers.
    pub(crate) fn can_trust(&self, workspace: &str) -> bool {
        let groups = self.ivars().groups.borrow();
        let shown = (groups.iter().flat_map(|(_, shown)| shown)).find(|w| w.id == workspace);
        shown.is_some_and(|w| !w.runs() && w.remote.is_none()) && self.server_can(workspace, CAN_TRUST)
    }

    /// Whether the server of `workspace` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    pub(crate) fn server_can(&self, workspace: &str, what: &str) -> bool {
        let groups = self.ivars().groups.borrow();
        let at = (groups.iter()).position(|(_, shown)| shown.iter().any(|w| w.id == workspace));
        at.is_some_and(|at| self.ivars().hosts.borrow().get(at).is_some_and(|host| host.can(what)))
    }

    /// Asks whether to take `workspace` off its server's list, saying its files stay.
    fn ask_remove(&self, workspace: &Workspace) {
        let shown = workspace.clone();
        let weak = Weak::from(self);
        screen::confirm(
            self,
            &tf("„{}“ entfernen?", &[&workspace.name]),
            t("Der Arbeitsbereich verschwindet vom Server und von allen Geräten. Seine Dateien bleiben erhalten."),
            t("Arbeitsbereich entfernen"),
            true,
            move || {
                if let Some(this) = weak.load() {
                    this.remove(&shown, false);
                }
            },
        );
    }

    /// Has the server take `workspace` off its list, ending what runs there with `stop`; what still runs is named
    /// first.
    fn remove(&self, workspace: &Workspace, stop: bool) {
        let action = Action::RemoveWorkspace {
            workspace: workspace.id.clone(),
            stop,
        };
        let weak = Weak::from(self);
        let shown = workspace.clone();
        let mtm = self.mtm();
        crate::remote::request_while(
            mtm,
            action,
            self.ivars().demo,
            crate::remote::watch(self),
            Box::new(move |_, done| {
                let Some(this) = weak.load() else { return };
                match done {
                    Ok(Some(Detail::Busy(running))) => this.ask_stop(&shown, &running),
                    Ok(_) => crate::link::announce(),
                    Err(why) => screen::alert(this.as_super().as_super(), t("Nicht ausgeführt"), &why),
                }
            }),
        );
    }

    /// Asks whether to end `running`, what still runs in `workspace`, and remove it then.
    fn ask_stop(&self, workspace: &Workspace, running: &[String]) {
        let shown = workspace.clone();
        let weak = Weak::from(self);
        screen::confirm(
            self,
            t("Im Arbeitsbereich läuft noch etwas"),
            &tf(
                "Noch offen: {}. Beim Entfernen enden sie; die Dateien bleiben erhalten.",
                &[&running.join(", ")],
            ),
            t("Beenden und entfernen"),
            true,
            move || {
                if let Some(this) = weak.load() {
                    this.remove(&shown, true);
                }
            },
        );
    }
}

/// Asks whether to trust `workspace`'s folder and has the owner confirm it, then has its server trust it.
pub(crate) fn ask_trust(from: &UIViewController, workspace: &Workspace, demo: bool) {
    let shown = workspace.clone();
    let weak = Weak::from(from);
    let alert_title = tf("„{}“ vertrauen?", &[&workspace.name]);
    screen::confirm(
        from,
        &alert_title,
        crate::create::trust_text(),
        t("Vertrauen"),
        false,
        move || {
            let Some(from) = weak.load() else { return };
            let shown = shown.clone();
            crate::create::confirm_owner(&*from, demo, move |from| {
                let action = Action::TrustWorkspace {
                    workspace: shown.id.clone(),
                    trusted: true,
                };
                screen::perform(from, action, demo, |_, done| {
                    if done {
                        crate::link::announce();
                    }
                });
            });
        },
    );
}
