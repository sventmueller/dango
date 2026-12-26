//! What `ide_ui_remote` asks of the app about its remote workspaces.

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent::{SecretError, SecretStore};
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_remote::Target;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_remote::{EventsHost, Passwords, Read, Remote, RemotesHost, SecretsHost, SshHost, WindowsHost};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSWindow;
use splat_i18n::t;

use crate::remote::runs_there_changed;
use crate::window::{AppContext, Back};

/// The app as the host of its remote workspaces: it holds the way back to the app context, so it looks nothing up.
pub(crate) struct RemoteHost {
    back: Back,
    passwords: &'static Kept,
}

impl RemoteHost {
    /// Makes the app the host of its remote workspaces, with the passwords in `secrets`, and starts listening for
    /// ssh's questions; once, when the app context exists.
    pub(crate) fn install(cx: &AppContext, back: Back, secrets: Arc<dyn SecretStore>) {
        let passwords = Box::leak(Box::new(Kept(secrets)));
        ide_ui_remote::install(Box::leak(Box::new(RemoteHost { back, passwords })));
        cx.remotes().start();
    }
}

impl RemotesHost for RemoteHost {
    fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        self.back.with(|cx| cx.remotes().by_token(token)).flatten()
    }

    fn take_server(&self, token: &str) -> Option<Target> {
        self.back.with(|cx| cx.remotes().take_server(token)).flatten()
    }

    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        self.back.with(|cx| cx.remotes().of_folder(folder)).flatten()
    }
}

impl WindowsHost for RemoteHost {
    fn window_of(&self, base: &Path) -> Option<Retained<NSWindow>> {
        self.back
            .with(|cx| {
                let owner = cx
                    .windows()
                    .find(|w| !w.is_closed() && w.folder().project().as_deref() == Some(base));
                owner
                    .or_else(|| crate::window::frontmost_in(cx, MainThreadMarker::new()?))?
                    .window()
            })
            .flatten()
    }

    fn front_window(&self) -> Option<Retained<NSWindow>> {
        self.back
            .with(|cx| crate::window::frontmost_in(cx, MainThreadMarker::new()?)?.window())
            .flatten()
    }
}

impl SecretsHost for RemoteHost {
    fn passwords(&self) -> &'static dyn Passwords {
        self.passwords
    }

    fn keychain_lane(&self) -> &'static Lane {
        ide_secrets::keychain_lane()
    }
}

impl SshHost for RemoteHost {
    fn ssh_hosts(&self) -> Vec<String> {
        ide_suggest::ssh_hosts(&ide_core::paths::home())
    }

    /// Options of the self-test's own ssh configuration, from `IDE_REMOTE_SSH_OPTIONS`, separated by spaces.
    fn ssh_options(&self) -> Vec<String> {
        #[cfg(feature = "selftest")]
        if let Some(options) = std::env::var_os("IDE_REMOTE_SSH_OPTIONS") {
            return options
                .to_string_lossy()
                .split_whitespace()
                .map(str::to_string)
                .collect();
        }
        Vec::new()
    }
}

impl EventsHost for RemoteHost {
    fn changed(&self) {
        self.back.with(|cx| changed(cx));
    }

    fn resume(&self, remote: &Rc<Remote>) {
        self.back.with(|cx| {
            for window in cx.windows().all() {
                if crate::window::remote_of(&window).is_some_and(|own| Rc::ptr_eq(&own, remote)) {
                    crate::terminal::restart_ended(&window);
                }
            }
        });
        self.back.with(|cx| {
            ide_ui_agent::resume_in(cx.agent(), &remote.base);
            crate::companion::served::connected(cx, remote);
            orders_changed(cx, &remote.base);
        });
    }

    fn copy_changed(&self, remote: &Rc<Remote>, _files: &[std::path::PathBuf], rescan: bool) {
        if !rescan {
            return;
        }
        self.back.with(|cx| {
            for window in cx.windows().all() {
                if crate::window::remote_of(&window).is_some_and(|own| Rc::ptr_eq(&own, remote)) {
                    crate::window::rescan_folder(&window);
                }
            }
        });
    }

    fn runs_there_changed(&self, remote: &Rc<Remote>) {
        self.back
            .with(|cx| ide_ui_git::trust_changed_in(cx.git(), &remote.base));
        self.back.with(|cx| {
            crate::editor::git_changed(cx.editor(), &remote.base);
            runs_there_changed(cx, &remote.base);
            crate::debug::trust_changed(cx, &remote.base);
        });
        self.back.with(|cx| {
            ide_ui_agent::resume_in(cx.agent(), &remote.base);
            crate::companion::served::connected(cx, remote);
            orders_changed(cx, &remote.base);
        });
    }

    fn running_allowed(&self, remote: &Rc<Remote>) {
        crate::companion::served::allowed(remote);
        let Some(home) = remote.home_there() else { return };
        let folder = remote.target().folder_in(&home);
        // A whole home folder is never trusted, so the server's factory would refuse its orders without a word.
        if !ide_project::trust::too_broad(Path::new(&folder), Path::new(&home)) {
            return;
        }
        if let Some(window) = self.window_of(&remote.base) {
            Alert::new(window.mtm(), t("Die Software Factory arbeitet nicht im ganzen Home-Ordner"))
                .informative(t(
                    "Sie arbeitet nur in einem Projektordner: Öffne auf dem Mac einen Ordner darin als eigenen entfernten Arbeitsbereich. Git, Tests und CI laufen im Home-Ordner weiter auf dem Server.",
                ))
                .button(t("OK"), Role::Plain)
                .sheet(&window, |_| {});
        }
    }

    fn server_removed(&self, account: &str) {
        self.back.with(|cx| crate::companion::grant::uninstalled(cx, account));
    }

    fn is_quitting(&self) -> bool {
        self.back.with(|cx| cx.session().is_quitting()).unwrap_or(true)
    }
}

/// The passwords of remote machines in the app's store of secrets: the keychain, in the self-test memory.
struct Kept(Arc<dyn SecretStore>);

impl Passwords for Kept {
    fn get(&self, account: &str) -> Read {
        self.0.get(account).map_err(explained)
    }

    fn set(&self, account: &str, password: &str) -> Result<(), Explained> {
        self.0.set(account, password).map_err(explained)
    }

    fn delete(&self, account: &str) -> Result<(), Explained> {
        self.0.delete(account).map_err(explained)
    }
}

/// Whether the orders of the remote workspace with copy `base` may run on its machine may have changed: its windows
/// attach the folder there and their Software Factory looks again.
fn orders_changed(cx: &Rc<AppContext>, base: &Path) {
    for window in cx.windows().all().iter().filter(|w| !w.is_closed()) {
        if window.folder().project_root().as_deref() == Some(base) {
            crate::leitstand::attached(cx, window);
        }
    }
    cx.leitstand().changed_elsewhere(base);
}

fn explained(error: SecretError) -> Explained {
    Explained(error.to_string())
}

/// A remote workspace's connection or its agents changed: the agents are looked for again, and every window names
/// its workspaces anew.
fn changed(cx: &AppContext) {
    ide_ui_agent::agents_changed(cx.agent());
    for window in cx.windows().all().iter().filter(|w| !w.is_closed()) {
        window.folder().update_title();
        window.workspace().refresh_panel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_go_to_the_store_and_its_refusal_comes_back_explained() {
        let kept = Kept(Arc::new(ide_secrets::Memory::default()));
        assert_eq!(kept.get("dev@server").unwrap(), None);
        kept.set("dev@server", "secret").unwrap();
        assert_eq!(kept.get("dev@server").unwrap().as_deref(), Some("secret"));
        kept.delete("dev@server").unwrap();
        assert_eq!(kept.get("dev@server").unwrap(), None);

        let refusing = Kept(Arc::new(ide_secrets::NotReady));
        let refused = refusing.get("dev@server").unwrap_err();
        assert!(refused.0.contains("not ready"), "{}", refused.0);
        assert!(refusing.set("dev@server", "secret").is_err());
        assert!(refusing.delete("dev@server").is_err());
    }
}
