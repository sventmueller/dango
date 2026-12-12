//! The Dango server on a remote workspace's host (E119, E296, R30): after a connect the app offers to install the one
//! it carries for the host's processor where the host has none, replaces the one it installed when its version
//! differs without asking again, and removes it when the user asks. A host the user declined is not asked again.

use std::path::PathBuf;
use std::rc::Rc;

use ide_core::main_soon;
use ide_core::settings::{State, StateKey};
use ide_remote::server::{Failed, Found, Server, Setup};
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadOnly;
use splat_i18n::{t, tf};

use super::Remote;
use crate::host::host;

/// The accounts whose host the user did not want the server on.
const DECLINED: StateKey<Vec<String>> = StateKey::new("remoteServerDeclined", Vec::new);

/// The program this build carries for `arch`, in the bundle's resources.
fn carried(arch: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe
        .parent()?
        .parent()?
        .join("Resources/linux")
        .join(arch)
        .join("ide-server");
    path.is_file().then_some(path)
}

fn name() -> &'static str {
    &ide_core::identity().name
}

pub(super) fn declined(account: &str) -> bool {
    State::load_user().get(&DECLINED).iter().any(|known| known == account)
}

pub(super) fn set_declined(account: &str, declined: bool) {
    let mut state = State::load_user();
    let mut accounts = state.get(&DECLINED);
    accounts.retain(|known| known != account);
    if declined {
        accounts.push(account.to_string());
    }
    if let Err(error) = state.set(&DECLINED, &accounts) {
        ide_core::diag::report("remembering a declined server", error);
    }
}

impl Remote {
    /// Whether the last look at the host found a Dango server there.
    pub fn has_server(&self) -> bool {
        self.server.borrow().server.is_some()
    }

    /// Whether the server there writes its own state to iCloud, as the last pairing check found.
    pub fn published(&self) -> bool {
        self.published.get()
    }

    /// The pairing check found whether the server there writes its own state to iCloud.
    pub fn set_published(&self, published: bool) {
        self.published.set(published);
    }

    /// The id the server there shows this workspace to the iPhone by, once it kept the workspace.
    pub fn served(&self) -> Option<String> {
        self.served.borrow().clone()
    }

    /// The server there kept this workspace under `id`.
    pub fn set_served(&self, id: Option<String>) {
        self.served.replace(id);
    }

    /// The look at the host found `found`: updates the server the app installed, or offers one where none is.
    pub(super) fn found_server(self: &Rc<Self>, found: Found) {
        self.server.replace(found.clone());
        let Some(program) = found.arch.and_then(carried) else {
            return;
        };
        if found.wants_update(&ide_core::identity().version) {
            self.install(program, false);
        } else if found.wants_install() && !declined(&self.target().account()) {
            self.offer(program);
        }
    }

    /// What the workspace's "Server" entry does: offers to install the server, or to remove the one the app installed.
    pub fn manage_server(self: &Rc<Self>) {
        let found = self.server.borrow().clone();
        match &found.server {
            Some(Server { ours: true, .. }) => self.ask_remove(),
            Some(Server { ours: false, .. }) => self.tell(
                &tf(
                    "Den {} Server auf {} hat jemand anderes installiert",
                    &[name(), &self.target().account()],
                ),
                &tf("{} entfernt ihn deshalb nicht.", &[name()]),
            ),
            None => match found.arch.and_then(carried) {
                Some(program) => {
                    set_declined(&self.target().account(), false);
                    self.offer(program);
                }
                None => objc2_app_kit::NSBeep(),
            },
        }
    }

    pub(super) fn offer(self: &Rc<Self>, program: PathBuf) {
        let Some(window) = host().window_of(&self.base) else {
            return;
        };
        let account = self.target().account();
        let weak = Rc::downgrade(self);
        Alert::new(window.mtm(), &tf("{} Server auf {} installieren?", &[name(), &account]))
            .informative(t(
                "Mit ihm laufen Terminals und Agenten auf dem Rechner weiter, wenn die Verbindung oder die App endet, und das iPhone erreicht ihn auch ohne Mac. Das Programm kommt in deinen Benutzerordner dort (~/.local/state) und startet bei Bedarf von selbst.",
            ))
            .button(t("Installieren"), Role::Plain)
            .button(t("Nicht installieren"), Role::CancelOnEscape)
            .sheet(&window, move |response| {
                let Some(remote) = weak.upgrade() else { return };
                if ide_ui_common::alert::first(response) {
                    remote.install(program, true);
                } else {
                    set_declined(&account, true);
                }
            });
    }

    pub(super) fn ask_remove(self: &Rc<Self>) {
        let Some(window) = host().window_of(&self.base) else {
            return;
        };
        let weak = Rc::downgrade(self);
        Alert::new(window.mtm(), &tf("{} Server von {} entfernen?", &[name(), &self.target().account()]))
            .warning()
            .informative(t(
                "Terminals und Agenten, die dort im Server laufen, enden. Seine Daten auf dem Rechner werden gelöscht, auch die Kopplung mit iCloud.",
            ))
            .button(t("Entfernen"), Role::Destructive)
            .button(t("Abbrechen"), Role::CancelOnEscape)
            .sheet(&window, move |response| {
                if ide_ui_common::alert::first(response)
                    && let Some(remote) = weak.upgrade()
                {
                    remote.remove_server();
                }
            });
    }

    /// Uploads `program` in the background; `asked` when the user chose it, who then hears how it went.
    pub(super) fn install(self: &Rc<Self>, program: PathBuf, asked: bool) {
        let connection = self.connection();
        let token = self.token.clone();
        let identity = ide_core::identity();
        let (id, version) = (identity.bundle_id.clone(), identity.version.clone());
        ide_core::thread::detach_or_run("installing the server there", move || {
            let result = ide_remote::server::install(&connection, &program, &id, &version);
            main_soon(move || {
                if let Some(remote) = host().by_token(&token) {
                    remote.installed(result, &version, asked);
                }
            });
        });
    }

    pub(super) fn installed(self: &Rc<Self>, result: Result<Setup, Failed>, version: &str, asked: bool) {
        let account = self.target().account();
        match result {
            Ok(setup) => {
                self.server.borrow_mut().server = Some(Server {
                    version: version.to_string(),
                    ours: true,
                });
                host().resume(self);
                if setup.ends_at_logout() {
                    self.tell(
                        &tf("Der {} Server endet, wenn du dich von {} abmeldest", &[name(), &account]),
                        t("Damit er weiterläuft, führe dort einmal „loginctl enable-linger“ aus."),
                    );
                }
            }
            Err(Failed::CannotRun) => self.tell(
                &tf("{} Server auf {} nicht installiert", &[name(), &account]),
                t("Der Rechner führt keine Programme aus ~/.local/state aus; der Ordner ist wohl mit „noexec“ eingebunden."),
            ),
            Err(Failed::Other(why)) if asked => {
                self.tell(&tf("{} Server auf {} nicht installiert", &[name(), &account]), &why);
            }
            Err(Failed::Other(why)) => ide_core::diag::report("updating the server there", why),
        }
    }

    pub(super) fn remove_server(self: &Rc<Self>) {
        let connection = self.connection();
        let token = self.token.clone();
        let id = ide_core::identity().bundle_id.clone();
        ide_core::thread::detach_or_run("removing the server there", move || {
            let result = ide_remote::server::uninstall(&connection, &id);
            main_soon(move || {
                let Some(remote) = host().by_token(&token) else { return };
                match result {
                    Ok(()) => {
                        remote.server.borrow_mut().server = None;
                        set_declined(&remote.target().account(), true);
                    }
                    Err(failed) => {
                        let why = match failed {
                            Failed::CannotRun => String::new(),
                            Failed::Other(why) => why,
                        };
                        remote.tell(
                            &tf("{} Server auf {} nicht entfernt", &[name(), &remote.target().account()]),
                            &why,
                        );
                    }
                }
            });
        });
    }

    fn tell(&self, message: &str, detail: &str) {
        let Some(window) = host().window_of(&self.base) else {
            return;
        };
        Alert::new(window.mtm(), message)
            .informative(detail)
            .button(t("OK"), Role::Plain)
            .sheet(&window, |_| {});
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_binary_carries_no_server() {
        assert!(carried("x86_64").is_none());
    }
}
