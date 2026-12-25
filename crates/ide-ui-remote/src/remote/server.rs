//! The Dango server on a remote workspace's host (E119, E296, R30): after a connect the app offers to install the one
//! it carries for the host's processor where the host has none, replaces the one it installed with a later one without
//! asking again, and removes it when the user asks. A host the user declined is not asked again. A running server
//! older than the one installed restarts at once while nothing runs in it, else after the user's answer (R120).

use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use ide_core::main_soon;
use ide_core::settings::{State, StateKey};
use ide_remote::server::{Failed, Found, IdleRestart, Running, Server, Setup};
use ide_ui_common::alert::{Alert, Role};
use objc2::MainThreadOnly;
use splat_i18n::{t, tf};

use super::Remote;
use crate::host::{events_host, remotes_host, windows_host};

/// How often the app asks whether the work the user waits for is done.
const POLL: Duration = Duration::from_secs(30);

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
        .join("ide-server")
        .with_extension(ide_remote::packed::EXTENSION);
    path.is_file().then_some(path)
}

/// The server this build carries for a host of processor `arch`, for a server added without a workspace (E385).
pub fn carried_server(arch: &str) -> Option<PathBuf> {
    carried(arch)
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
        } else if found.server.is_some_and(|server| server.ours) {
            self.look_at_running();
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
        let Some(window) = windows_host().window_of(&self.base) else {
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
        let Some(window) = windows_host().window_of(&self.base) else {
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
                if let Some(remote) = remotes_host().by_token(&token) {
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
                events_host().resume(self);
                self.look_at_running();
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
                let Some(remote) = remotes_host().by_token(&token) else {
                    return;
                };
                match result {
                    Ok(()) => {
                        remote.server.borrow_mut().server = None;
                        remote.restart.borrow_mut().over();
                        set_declined(&remote.target().account(), true);
                        events_host().server_removed(&remote.target().account());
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

    /// Asks the server running there for its version and work, to restart it when the installed program is another.
    fn look_at_running(self: &Rc<Self>) {
        let connection = self.connection();
        let token = self.token.clone();
        ide_core::thread::detach_or_run("asking the server there", move || {
            let running = ide_remote::server::running(&connection);
            main_soon(move || {
                if let Some(remote) = remotes_host().by_token(&token) {
                    remote.running_found(running);
                }
            });
        });
    }

    fn running_found(self: &Rc<Self>, running: Result<Option<Running>, Failed>) {
        let installed = self
            .server
            .borrow()
            .server
            .as_ref()
            .map(|server| server.version.clone());
        let running = running.unwrap_or_else(|error| {
            // It may pass, and the user waits for the restart.
            ide_core::diag::report("asking the server there", format!("{error:?}"));
            None
        });
        let Some(running) = running else {
            return self.wait_until_idle();
        };
        if installed.is_none_or(|installed| installed == running.version) {
            self.restart.borrow_mut().over();
        } else if running.idle() || self.restart.borrow().waits() {
            self.restart_when_idle();
        } else {
            self.ask_restart(&running);
        }
    }

    /// Asks whether the outdated server there restarts now or once its work is done.
    fn ask_restart(self: &Rc<Self>, running: &Running) {
        let Some(window) = windows_host().window_of(&self.base) else {
            return;
        };
        let weak = Rc::downgrade(self);
        Alert::new(
            window.mtm(),
            &tf("{} Server auf {} neu starten?", &[name(), &self.target().account()]),
        )
        .informative(&informative(running))
        .button(t("Wenn fertig"), Role::Plain)
        .button(t("Jetzt neu starten"), Role::Destructive)
        .sheet(&window, move |response| {
            let Some(remote) = weak.upgrade() else { return };
            if !ide_ui_common::alert::first(response) {
                remote.restart_server(true);
            } else {
                remote.restart.borrow_mut().wait();
                remote.wait_until_idle();
            }
        });
    }

    /// Looks again after a while whether the server there is free to restart, as long as the user waits for it, also
    /// over an end of the connection.
    fn wait_until_idle(&self) {
        let Some(look) = self.restart.borrow_mut().plan_look() else {
            return;
        };
        let token = self.token.clone();
        ide_core::main_after(POLL, move || {
            let Some(remote) = remotes_host().by_token(&token) else {
                return;
            };
            if !remote.restart.borrow_mut().look_due(look) {
                return;
            }
            if remote.state() == ide_remote::State::Connected {
                remote.look_at_running();
            } else {
                remote.wait_until_idle();
            }
        });
    }

    /// Has the server there restart with the program installed now if nothing runs in it as it takes the call; else it
    /// is asked again later where the user waits for it, or the user now.
    fn restart_when_idle(self: &Rc<Self>) {
        let connection = self.connection();
        let token = self.token.clone();
        ide_core::thread::detach_or_run("restarting the server there", move || {
            let result = ide_remote::server::restart_if_idle(&connection);
            main_soon(move || {
                if let Some(remote) = remotes_host().by_token(&token) {
                    remote.idle_restarted(result);
                }
            });
        });
    }

    fn idle_restarted(self: &Rc<Self>, result: Result<IdleRestart, Failed>) {
        match result {
            Ok(IdleRestart::Restarted) => {
                self.restart.borrow_mut().over();
                events_host().resume(self);
            }
            Ok(IdleRestart::Busy(_)) if self.restart.borrow().waits() => self.wait_until_idle(),
            Ok(IdleRestart::Busy(running)) => self.ask_restart(&running),
            Err(Failed::CannotRun) => {
                let waited = self.restart.borrow().waits();
                self.restart.borrow_mut().over();
                self.not_restarted(waited, if waited { "" } else { "it cannot run" });
            }
            Err(Failed::Other(why)) => {
                ide_core::diag::report("restarting the server there", why);
                self.wait_until_idle();
            }
        }
    }

    /// Restarts the server there with the program installed now; `asked` when the user chose it, who then hears of a
    /// failure.
    fn restart_server(self: &Rc<Self>, asked: bool) {
        self.restart.borrow_mut().over();
        let connection = self.connection();
        let token = self.token.clone();
        ide_core::thread::detach_or_run("restarting the server there", move || {
            let result = ide_remote::server::restart(&connection);
            main_soon(move || {
                let Some(remote) = remotes_host().by_token(&token) else {
                    return;
                };
                let why = match result {
                    Ok(()) => return events_host().resume(&remote),
                    Err(Failed::CannotRun) => String::new(),
                    Err(Failed::Other(why)) => why,
                };
                remote.not_restarted(asked, &why);
            });
        });
    }

    /// The server there did not restart for the reason `why`, which the user hears where they `asked` for it.
    fn not_restarted(&self, asked: bool, why: &str) {
        if asked {
            self.tell(
                &tf(
                    "{} Server auf {} nicht neu gestartet",
                    &[name(), &self.target().account()],
                ),
                why,
            );
        } else {
            ide_core::diag::report("restarting the server there", why);
        }
    }

    fn tell(&self, message: &str, detail: &str) {
        let Some(window) = windows_host().window_of(&self.base) else {
            return;
        };
        Alert::new(window.mtm(), message)
            .informative(detail)
            .button(t("OK"), Role::Plain)
            .sheet(&window, |_| {});
    }
}

/// The text of the restart question for a server in which `running` runs, as far as it says so.
fn informative(running: &Running) -> String {
    let mut text = t("Das Update ist installiert, der Server läuft aber noch mit der alten Version.").to_string();
    let mut add = |sentence: &str| {
        text.push(' ');
        text.push_str(sentence);
    };
    if !running.running.is_empty() {
        add(&tf(
            "Ein Neustart beendet, was gerade in ihm läuft: {}.",
            &[running.running.join(", ").as_str()],
        ));
    }
    if running.unknown {
        add(t(
            "Was alles in ihm läuft, kann er gerade nicht sagen; ein Neustart beendet es.",
        ));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::windows_asked;

    #[test]
    fn the_restart_question_names_the_work_it_ends() {
        let running = |names: &[&str], unknown| Running {
            version: "1.0.48".into(),
            running: names.iter().map(ToString::to_string).collect(),
            unknown,
        };
        let cannot = t("Was alles in ihm läuft, kann er gerade nicht sagen; ein Neustart beendet es.");
        let known = informative(&running(&["claude", "bash"], false));
        assert!(known.contains("claude, bash") && !known.contains(cannot));
        assert!(informative(&running(&[], true)).contains(cannot));
        let some = informative(&running(&["claude"], true));
        assert!(some.contains("claude") && some.contains(cannot), "{some}");
    }

    #[test]
    fn the_restart_the_user_waits_for_outlasts_an_error_that_may_pass() {
        let bench = crate::testing::Bench::new("remote-restart-due", "box", "app");
        let remote = &bench.remote;
        let failed = || Failed::Other("the connection ended".into());
        remote.running_found(Err(failed()));
        assert!(!remote.restart.borrow().waits(), "nobody waits for it");
        for fail in [
            (|remote, failed| remote.running_found(Err(failed))) as fn(&Rc<Remote>, Failed),
            |remote, _| remote.running_found(Ok(None)),
            |remote, failed| remote.idle_restarted(Err(failed)),
        ] {
            remote.restart.borrow_mut().over();
            remote.restart.borrow_mut().wait();
            fail(remote, failed());
            let mut restart = remote.restart.borrow_mut();
            assert!(restart.waits() && restart.plan_look().is_none(), "it looks again");
        }
        remote.idle_restarted(Err(Failed::CannotRun));
        assert!(!remote.restart.borrow().waits(), "that does not pass");
        remote.restart.borrow_mut().wait();
        remote.idle_restarted(Ok(IdleRestart::Restarted));
        assert!(!remote.restart.borrow().waits());
    }

    #[test]
    fn an_install_says_what_the_user_has_to_know_and_a_failed_update_nothing() {
        let bench = crate::testing::Bench::new("remote-installed", "box", "app");
        let remote = &bench.remote;
        let says = |result, asked| {
            windows_asked();
            remote.installed(result, "1.0", asked);
            windows_asked() == 1
        };
        let failed = || Failed::Other("the upload failed".into());
        assert!(says(Err(Failed::CannotRun), true), "the folder there runs no programs");
        assert!(says(Err(Failed::CannotRun), false), "also after an update");
        assert!(says(Err(failed()), true));
        assert!(!says(Err(failed()), false), "an update nobody asked for");
        assert!(!remote.has_server());
        let setup = |linger| Setup {
            systemd: true,
            linger: Some(linger),
        };
        assert!(!says(Ok(setup(true)), true));
        assert!(says(Ok(setup(false)), true), "the server ends at logout");
        assert!(remote.has_server());
    }

    #[test]
    fn a_host_this_build_carries_no_server_for_is_offered_none() {
        let bench = crate::testing::Bench::new("remote-none-carried", "box", "app");
        windows_asked();
        bench.remote.found_server(Found {
            arch: Some("x86_64"),
            server: None,
        });
        assert_eq!(windows_asked(), 0);
        assert!(!bench.remote.has_server());
    }

    #[test]
    fn a_test_binary_carries_no_server() {
        assert!(carried("x86_64").is_none());
    }
}
