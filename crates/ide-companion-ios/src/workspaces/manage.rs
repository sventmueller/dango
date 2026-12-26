//! What the list does with a server's workspaces (docs/phase-25.md, E388): making a workspace, trusting and removing one, and what the list says while there is no server or no workspace (E387).

use ide_companion::{Action, Device, Workspace};
use objc2::rc::{Retained, Weak};
use objc2::{ClassType, DefinedClass, MainThreadOnly};
use objc2_foundation::NSIndexPath;
use objc2_ui_kit::{NSIndexPathUIKitAdditions, UIContentUnavailableConfiguration, UIContextMenuConfiguration};
use splat_i18n::{t, tf};

use super::{WorkspacesController, index};
use crate::appearance::ns;
use crate::direct::route::Route;
use crate::screen;
use crate::workspaces_model::listing::{Offer, Quiet, Removal, Row};

impl WorkspacesController {
    /// Below a server's section: that it does not answer, else that it has no workspace yet.
    pub(super) fn footer_text(&self, section: usize) -> Option<&'static str> {
        let listing = self.ivars().listing.borrow();
        let (device, prefix, first) = listing.machine(section)?;
        let mut quiet = Quiet {
            silent: None,
            only_listed: first.and_then(|first| Route::to(first).only_listed()),
        };
        if let Some(prefix) = prefix.filter(|_| !self.ivars().demo) {
            quiet.silent = match device {
                // A Linux server writes nothing to iCloud; whether it answers is whether its last direct read reached it.
                Device::Linux => Some(Route::of_prefix(prefix))
                    .filter(Route::silent)
                    .map(|route| route.why_silent()),
                Device::Mac => matches!(crate::context::reachable(self.mtm(), prefix), Some((false, _)))
                    .then(|| t("Der Mac antwortet nicht. Ist er wach und Dango geöffnet?")),
            };
        }
        listing.footer(section, quiet)
    }

    /// Covers the list while no server is known with the way to pair one; a Mac with Dango connects itself.
    pub(super) fn show_empty(&self) {
        let vc = self.as_super().as_super();
        if !self.ivars().listing.borrow().is_empty() {
            return screen::clear(vc);
        }
        let empty = self.ivars().records.borrow().empty();
        if !empty.pairs {
            return screen::empty(vc, empty.symbol, empty.title, Some(&empty.why));
        }
        let mtm = self.mtm();
        let state = UIContentUnavailableConfiguration::emptyConfiguration(mtm);
        state.setImage(crate::appearance::image(empty.symbol, 44.0).as_deref());
        state.setText(Some(&ns(empty.title)));
        state.setSecondaryText(Some(&ns(&empty.why)));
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

    /// Starts making a workspace on the server with target `target`.
    pub(super) fn create_on(&self, target: String) {
        let server = crate::create::Server {
            target,
            demo: self.ivars().demo,
        };
        crate::create::start(self.as_super().as_super(), server);
    }

    /// The context menu of a workspace on a server that trusts and removes workspaces.
    pub(super) fn menu_of(&self, path: &NSIndexPath) -> Option<Retained<UIContextMenuConfiguration>> {
        let offers = (self.ivars().listing.borrow()).offers(index(path.section()), index(path.row()));
        let Some(Row::Workspace(workspace)) = self.row_at(path) else {
            return None;
        };
        let mtm = self.mtm();
        let actions = (offers.into_iter())
            .map(|offer| {
                let (weak, shown) = (Weak::from(self), workspace.clone());
                match offer {
                    Offer::Trust => screen::action(mtm, t("Vertrauen …"), Some("checkmark.shield"), move || {
                        if let Some(this) = weak.load() {
                            crate::create::ask_trust(this.as_super().as_super(), &shown, this.ivars().demo);
                        }
                    }),
                    Offer::Remove => {
                        screen::destructive(mtm, t("Arbeitsbereich entfernen"), "minus.circle", move || {
                            if let Some(this) = weak.load() {
                                this.ask_remove(&shown);
                            }
                        })
                    }
                }
            })
            .collect();
        screen::menu(mtm, actions)
    }

    /// Whether the server of `workspace` trusts its folder when the iPhone asks, as the list's menu offers.
    pub(super) fn can_trust(&self, workspace: &str) -> bool {
        self.ivars().listing.borrow().can_trust(workspace)
    }

    /// Whether the server of `workspace` says it can `what`, one of [`ide_companion::SERVER_CAN`].
    pub(super) fn server_can(&self, workspace: &str, what: &str) -> bool {
        self.ivars().listing.borrow().server_can(workspace, what)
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
                match Removal::of(done) {
                    Removal::Busy(running) => this.ask_stop(&shown, &running),
                    Removal::Done => crate::signals::announce(),
                    Removal::Refused(why) => screen::alert(this.as_super().as_super(), t("Nicht ausgeführt"), &why),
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
