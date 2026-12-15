//! Remote workspaces (Tapa's E25, E217): a folder window whose folder on this Mac is a read-only copy of one on another
//! machine (E207), where its terminals and agents run through `ide_ui_remote`, and what that crate asks of the app.
//! What needs more than reading the copy is greyed with [`unavailable`] (E215, E101), and nothing a remote workspace
//! starts runs on this Mac (E209).

use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use ide_agent::{SecretError, SecretStore};
use ide_core::explain::Explained;
use ide_core::lane::Lane;
use ide_remote::State;
use ide_terminal::Program;
use ide_ui_common::alert::{Alert, Role};
use ide_ui_common::workbench::Panel;
use ide_ui_remote::{Host, Passwords, Read, Remote};
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly, Message};
use objc2_app_kit::{NSBeep, NSWindow};
use splat_i18n::t;

use crate::context::AppContext;
use crate::leitstand::Back;
use crate::window::WindowController;

#[cfg(test)]
pub(crate) mod testing;
mod tools;

pub(crate) use tools::{open_page, prettier_there};

/// The app as the host of its remote workspaces: it holds the way back to the app context, so it looks nothing up
/// (E143).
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

impl Host for RemoteHost {
    fn by_token(&self, token: &str) -> Option<Rc<Remote>> {
        self.back.with(|cx| cx.remotes().by_token(token)).flatten()
    }

    fn of_folder(&self, folder: &Path) -> Option<Rc<Remote>> {
        self.back.with(|cx| cx.remotes().of_folder(folder)).flatten()
    }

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
        ide_ui_agent::resume_in(&remote.base);
        if let Some(held) = self.back.with(|cx| held(cx, remote)) {
            crate::companion::held::connected(remote.connection(), held);
        }
        self.back.with(|cx| orders_changed(cx, &remote.base));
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
        ide_ui_git::trust_changed_in(&remote.base);
        crate::editor::git_changed(&remote.base);
        self.back.with(|cx| {
            tools::runs_there_changed(cx, &remote.base);
            crate::debug::trust_changed(cx, &remote.base);
        });
        ide_ui_agent::resume_in(&remote.base);
        if remote.runs_there()
            && let Some(held) = self.back.with(|cx| held(cx, remote))
        {
            crate::companion::held::trusted(remote.connection(), held);
        }
        self.back.with(|cx| orders_changed(cx, &remote.base));
    }

    fn running_allowed(&self, remote: &Rc<Remote>) {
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

    fn passwords(&self) -> &'static dyn Passwords {
        self.passwords
    }

    fn is_quitting(&self) -> bool {
        self.back.with(|cx| cx.session().is_quitting()).unwrap_or(true)
    }

    fn keychain_lane(&self) -> &'static Lane {
        ide_secrets::keychain_lane()
    }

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

/// The remote workspaces open in `cx` on the machine of `remote`, `remote` among them, as their server keeps them for
/// the iPhone: the list replaces what this Mac held there before, so one it closed is let go.
fn held(cx: &AppContext, remote: &Rc<Remote>) -> crate::companion::held::Held {
    let account = remote.target().account();
    let mut open = vec![remote.clone()];
    for window in cx.windows().all().iter().filter(|w| !w.is_closed()) {
        if let Some(other) = crate::window::remote_of(window)
            && other.target().account() == account
            && !open.iter().any(|known| known.base == other.base)
        {
            open.push(other);
        }
    }
    crate::companion::held::Held {
        by: objc2::rc::autoreleasepool(|_| ide_ui_companion::computer_name()).unwrap_or_else(|| "Mac".to_owned()),
        workspaces: open
            .iter()
            .map(|remote| (remote.base.clone(), held_workspace(remote)))
            .collect(),
    }
}

/// `remote` as its server keeps it, trusted there once the user let it run programs there (E209): the copy on this
/// Mac is never trusted, so its trust file has no say.
fn held_workspace(remote: &Remote) -> ide_wire::HeldWorkspace {
    let target = remote.target();
    let folder = std::path::PathBuf::from(&target.folder);
    let name = folder
        .file_name()
        .map_or_else(|| target.host.clone(), |name| name.to_string_lossy().into_owned());
    ide_wire::HeldWorkspace {
        folder,
        name,
        trusted: remote.runs_there(),
    }
}

/// Whether the orders of the remote workspace with copy `base` may run on its machine may have changed: its windows
/// attach the folder there and their Software Factory looks again (E305).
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
    ide_ui_agent::agents_changed();
    for window in cx.windows().all().iter().filter(|w| !w.is_closed()) {
        window.folder().update_title();
        window.workspace().refresh_panel();
    }
}

/// Why worktree threads, which need the folder on this Mac, are greyed in a remote workspace.
pub(crate) fn unavailable() -> &'static str {
    t("In einem entfernten Arbeitsbereich nicht verfügbar: Worktrees gibt es nur für Ordner auf diesem Mac.")
}

/// Whether a remote workspace offers `panel`: its workspaces, its files, the search in them, Git on the server (E212),
/// its agents, the tests, debugger, containers and CI of the server (E216) and the Software Factory there (E305).
pub(crate) fn offers(panel: Panel) -> bool {
    matches!(
        panel,
        Panel::Workspaces
            | Panel::Files
            | Panel::Search
            | Panel::Git
            | Panel::Agents
            | Panel::Tests
            | Panel::Debug
            | Panel::Containers
            | Panel::Ci
            | Panel::Leitstand
    )
}

/// The files there of the remote workspace `controller`'s window shows may have changed, as `trigger` says (E210).
pub(crate) fn sync(controller: &WindowController, trigger: ide_ui_remote::Trigger) {
    if let Some(remote) = crate::window::remote_of(controller) {
        remote.sync(trigger);
    }
}

/// Opens `path` with `open` in `controller`'s window: in a remote workspace the file of its copy that a path from
/// there or of the copy names, after fetching one the copy left out (E214, E210), and elsewhere `path` itself. A path
/// outside the folder there opens nothing, as no file of this Mac stands for it (E209).
pub(crate) fn open_via_copy(
    controller: &WindowController,
    path: &Path,
    open: impl FnOnce(&WindowController, &Path) + 'static,
) {
    let Some(remote) = crate::window::remote_of(controller) else {
        open(controller, path);
        return;
    };
    let window = controller.retain();
    let opened = remote.open_in_copy(path, move |here| {
        if !window.is_closed() {
            open(&window, &here);
        }
    });
    if !opened {
        NSBeep();
    }
}

/// The program of a terminal of `remote`'s workspace: the login shell there in `folder` with the shell integration,
/// started through the connection once it is open.
pub(crate) fn terminal_program(remote: &Remote, name: u64, folder: &str) -> Program {
    let shell = ide_terminal::integration::remote_shell(folder);
    let (program, args) =
        remote.terminal_program(&ide_remote::through_server(&shell, &format!("dango-{name:x}"), folder));
    Program::Command { program, args }
}

/// Ends the terminal named `name` in the server of `remote`'s host, as closing its tab does; nothing without one.
pub(crate) fn close_terminal(remote: &Remote, name: u64) {
    let script = ide_remote::with_server(&format!(r#""$_ide_server" close --name dango-{name:x}"#));
    let mut command = remote.connection().command(&script);
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    if let Err(error) = ide_process::Supervisor::global().spawn(command, ide_process::Kind::Tool, "ide-server close") {
        ide_core::diag::report("closing a remote terminal", &error);
    }
}

/// The row's view of `remote` in a workspaces panel.
pub(crate) fn row(remote: &Remote) -> ide_ui_workspaces::Remote {
    let target = remote.target();
    ide_ui_workspaces::Remote {
        account: target.account(),
        folder: target.folder.clone(),
        connection: connection(&remote.state()),
    }
}

fn connection(state: &State) -> ide_ui_workspaces::Connection {
    match state {
        State::Connecting => ide_ui_workspaces::Connection::Connecting,
        State::Connected => ide_ui_workspaces::Connection::Connected,
        State::Closed | State::Disconnected(_) => ide_ui_workspaces::Connection::Disconnected,
        State::Failed(_) => ide_ui_workspaces::Connection::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_remote_workspace_offers_its_files_git_agents_tools_and_factory() {
        let offered: Vec<Panel> = Panel::ALL.into_iter().filter(|panel| offers(*panel)).collect();
        assert_eq!(
            offered,
            [
                Panel::Workspaces,
                Panel::Files,
                Panel::Search,
                Panel::Agents,
                Panel::Leitstand,
                Panel::Git,
                Panel::Tests,
                Panel::Debug,
                Panel::Containers,
                Panel::Ci
            ]
        );
    }

    #[test]
    fn a_connection_that_ended_or_was_closed_shows_as_disconnected() {
        use ide_ui_workspaces::Connection;
        assert_eq!(connection(&State::Connected), Connection::Connected);
        assert_eq!(connection(&State::Closed), Connection::Disconnected);
        assert_eq!(
            connection(&State::Disconnected("reset".into())),
            Connection::Disconnected
        );
        assert_eq!(connection(&State::Failed("refused".into())), Connection::Failed);
        assert_eq!(connection(&State::Connecting), Connection::Connecting);
    }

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

    #[test]
    fn what_a_remote_workspace_lacks_is_said_in_one_sentence() {
        assert!(unavailable().to_lowercase().contains("worktree"), "{}", unavailable());
    }

    #[test]
    fn a_row_shows_the_account_the_folder_there_and_a_closed_connection() {
        let dir = ide_core::testing::scratch("remote-row");
        let workspace = testing::Workspace::new(&dir, "/srv/app");
        let row = row(&workspace.remote);
        assert_eq!(row.account, "dev@server.invalid:2222");
        assert_eq!(row.folder, "/srv/app");
        assert_eq!(row.connection, ide_ui_workspaces::Connection::Disconnected);
    }

    #[test]
    fn a_terminal_waits_for_the_connection_and_starts_the_shell_in_the_folder_there() {
        let dir = ide_core::testing::scratch("remote-terminal");
        let workspace = testing::Workspace::new(&dir, "/srv/app");
        let Program::Command { program, args } = terminal_program(&workspace.remote, 0x1f, "/srv/app") else {
            panic!("a remote terminal is a command");
        };
        assert_eq!(program, Path::new("/bin/sh"));
        assert_eq!(args[0], "-c");
        let script = &args[1];
        assert!(script.contains("dev@server.invalid"), "{script}");
        assert!(script.contains("check"), "{script}");
        // The folder goes as base64 of `/srv/app`.
        assert!(script.contains("L3Nydi9hcHA="), "{script}");
        assert!(
            script.contains("\"$_ide_server\" run --name"),
            "the host's server keeps the shell: {script}"
        );
        assert!(script.contains("dango-1f"), "{script}");
        let Program::Command { args, .. } = terminal_program(&workspace.remote, 0x20, "/srv/app/.worktrees/o1") else {
            panic!("a remote terminal is a command");
        };
        assert!(
            args[1].contains("L3Nydi9hcHAvLndvcmt0cmVlcy9vMQ=="),
            "an order's worktree there: {}",
            args[1]
        );
    }

    #[test]
    fn closing_a_terminal_asks_the_server_there_without_opening_a_connection() {
        let dir = ide_core::testing::scratch("remote-close");
        let workspace = testing::Workspace::new(&dir, "/srv/app");
        close_terminal(&workspace.remote, 0x1f);
        assert_eq!(
            workspace.remote.state(),
            State::Closed,
            "it opens no connection of its own"
        );
    }
}
