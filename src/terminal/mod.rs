//! The terminal tab (E8, E9, E199): Tapa's session view with the user's login shell, under a banner for a dev server
//! it started. The views reach the app through `crate::host::TerminalHost`; this module opens them in tabs, starts
//! their shells, runs the commands of the menus and shortcuts on the one with the keyboard focus and answers what the
//! rest of the app asks of them.

mod agent;
mod changes;
mod commands;
mod config;
pub(crate) mod keys;
mod over;
mod problems;
mod processes;
mod signals;
mod state;

use crate::window::TabId;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use ide_core::lane::Answer;
use ide_terminal::{Foreground, Session};
use objc2::MainThreadOnly;
use objc2::rc::Retained;
use splat_i18n::{t, tf};

use crate::terminal_views::{DevServerBanner, HeldCover, above};
use crate::util::main_soon;
use crate::window::AppContext;
use crate::window::{TabKind, WindowController};
pub(crate) use changes::{changed, opened};
pub(crate) use commands::{
    block_items, clear, context_items, copy_formatted_item, perform, perform_on_view, show_shortcuts, text_finder,
    tick_secure_entry, toggle_input_field, toggle_secure_entry, validate, with_view_items,
};
pub(crate) use config::{settings_changed, switch_off};
pub(crate) use ide_ui_terminal::TerminalView;
use ide_ui_terminal::ViewHandle;
use over::OfWindow;
pub(crate) use problems::{finished as command_finished, opened as editor_opened};
pub(crate) use processes::port_holder;
pub(crate) use signals::{came_to_front, follow_clicks};

/// How long a new terminal waits for the login shell's environment, which the app reads once at launch.
const ENVIRONMENT_WAIT: Duration = Duration::from_secs(30);

/// How long a line waits to be typed into a new terminal: the environment, both of direnv and mise, then the shell.
const TYPE_WAIT: Duration =
    Duration::from_secs(ENVIRONMENT_WAIT.as_secs() + 2 * crate::environment::PROJECT_TIMEOUT.as_secs() + 10);

/// The fish script of the app's own terminal before it took Tapa's terminal crates, which fish would load beside
/// Tapa's.
const OLD_FISH_INTEGRATION: &str = "shell-integration/fish/vendor_conf.d/ide-shell-integration.fish";

/// A terminal as the layout keeps it, opened again as a new shell in the folder it was in.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptTerminal {
    pub(crate) folder: PathBuf,
    /// The server's terminal it showed, which it joins again while that runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) server: Option<u64>,
}

impl ide_layout::Kind for KeptTerminal {
    const NAME: &'static str = "terminal";
}

/// A CLI thread of an older version, which the app no longer has; it opens again as a terminal.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) struct KeptCli {
    /// The CLI's name, such as `claude`.
    pub(crate) name: String,
    /// The CLI's id for the session, where the app could tell it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) session: Option<String>,
}

impl ide_layout::Kind for KeptCli {
    const NAME: &'static str = "cli";
}

/// Readies the terminal crates as the app starts: the suggestions' programs run through the supervisor, and the
/// shell integration of the app's own terminal from before Tapa's goes.
pub(crate) fn install() {
    ide_suggest::install_programs(&processes::Programs);
    let old = ide_core::cache_dir().join(OLD_FISH_INTEGRATION);
    let queued = ide_core::lane::UPKEEP.try_run(move || {
        if let Err(error) = ide_core::atomic_write::remove(&old) {
            crate::diag::report("removing the old fish integration", error);
        }
    });
    if queued.is_err() {
        crate::diag::report("removing the old fish integration", "the upkeep lane is full");
    }
}

/// Gives every open terminal fonts of `size` points.
pub(crate) fn set_font_size(cx: &AppContext, size: f64) {
    for view in cx.terminals().views().all() {
        view.set_font_size(size);
    }
}

/// The folder the shell of the terminal in tab `tab` of `controller`'s window last reported, for opening it again.
pub(crate) fn folder_of_tab(controller: &WindowController, tab: TabId) -> Option<PathBuf> {
    controller
        .context()
        .terminals()
        .kept_in(controller.id().get(), tab)
        .map(|view| view.cwd())
}

/// The folder the shell of the terminal in tab `tab` of `controller`'s window works in as the user closes it, for a new
/// shell there; in a remote workspace the one in its copy, also for a terminal its server keeps.
pub(crate) fn folder_of_closing(controller: &WindowController, tab: TabId) -> Option<PathBuf> {
    if crate::window::remote_of(controller).is_none() {
        return folder_of_tab(controller, tab);
    }
    let view = of_document(controller, tab)?;
    controller.context().terminals().folder_of(view.id())
}

/// The server's terminal that tab `tab` of `controller`'s window shows, for joining it again: by id in this Mac's
/// server, by name in a remote host's.
pub(crate) fn server_terminal_of_tab(controller: &WindowController, tab: TabId) -> Option<u64> {
    controller
        .context()
        .terminals()
        .kept_in(controller.id().get(), tab)
        .and_then(|view| {
            let joined = view.joined();
            joined
                .server
                .or(joined.remote)
                .or_else(|| ide_ui_terminal::rejoins(&view))
        })
}

/// A name for a new remote terminal that no other terminal of the host's server has.
fn new_remote_name() -> u64 {
    let since = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_micros()).unwrap_or(0)
}

pub(crate) fn of_document(controller: &WindowController, tab: TabId) -> Option<Retained<TerminalView>> {
    let shown = controller.context().terminals().shown_in(controller.id().get(), tab);
    shown.into_iter().next()
}

/// The document `tab` of `controller`'s window closes: the shell of a terminal in it ends now, as in Tapa, not only
/// once AppKit lets go of the view, and what it reported leaves the tab and the Dock icon.
pub(crate) fn closing(controller: &WindowController, tab: TabId) {
    for view in controller.context().terminals().shown_in(controller.id().get(), tab) {
        view.with_session(Session::close);
        problems::forget(controller.context(), view.id());
        // Quitting closes the windows too, while the terminals the server holds go on for the next launch.
        if controller.context().session().is_quitting() {
            continue;
        }
        if let Some(id) = view.joined().server {
            crate::server_terminal::close(controller.context(), id);
        }
        if let (Some(name), Some(remote)) = (view.joined().remote, crate::window::remote_of(controller)) {
            crate::remote::close_terminal(&remote, name);
        }
        ide_ui_terminal::release_session(&view);
    }
    signals::forget(controller, tab);
}

/// Opens a terminal tab in `cwd`, else in the window's folder or the home folder. A terminal the window restores
/// starts its shell only once it first shows.
pub(crate) fn open_tab(controller: &WindowController, cwd: Option<&Path>) {
    open(controller, cwd, None);
}

/// `open_tab` for a terminal the window restores, which joins the server's terminal `server` while that runs.
pub(crate) fn reopen_tab(controller: &WindowController, cwd: Option<&Path>, server: u64) {
    open(controller, cwd, Some(server));
}

/// `open_tab` for a terminal that ended, whose new shell starts in `cwd`; for a folder of a remote workspace's copy in
/// the folder there it stands for.
pub(crate) fn open_again(controller: &WindowController, cwd: Option<&Path>) {
    let there = crate::window::remote_of(controller).and_then(|remote| remote.there(cwd?));
    match there {
        Some(there) => open_there(controller, &there),
        None => open_tab(controller, cwd),
    }
}

/// Opens a terminal tab of `controller`'s remote workspace whose shell starts in `folder` on the machine there, a
/// folder outside its copy such as an order's worktree.
pub(crate) fn open_there(controller: &WindowController, folder: &Path) {
    open_in(controller, None, None, Opening::There(folder));
}

/// Opens a terminal tab in `cwd` for a tab the app's server keeps, `bind` hearing its view's number before its shell
/// starts, which then runs as that tab's.
pub(crate) fn open_kept(
    controller: &WindowController,
    cwd: Option<&Path>,
    bind: &dyn Fn(u64),
) -> Retained<TerminalView> {
    open_in(controller, cwd, None, Opening::Kept(bind))
}

/// `open_tab`, which hands back the view it opened.
fn open(controller: &WindowController, cwd: Option<&Path>, server: Option<u64>) -> Retained<TerminalView> {
    open_in(controller, cwd, server, Opening::Own)
}

enum Opening<'a> {
    /// As the Mac's own.
    Own,
    /// As the Mac's own, in a remote workspace with its shell in this folder on the machine there.
    There(&'a Path),
    /// For a tab a server keeps, which hears the view's number before its shell starts and runs its program as that
    /// tab's; in a remote workspace the shell is the server's there, which the tab's start names.
    Kept(&'a dyn Fn(u64)),
}

fn open_in(
    controller: &WindowController,
    cwd: Option<&Path>,
    server: Option<u64>,
    opening: Opening<'_>,
) -> Retained<TerminalView> {
    let cwd = cwd
        .map(Path::to_path_buf)
        .or_else(|| controller.folder().project_root())
        .or_else(|| controller.folder().project())
        .filter(|dir| !ide_ui_common::disk::folder_gone(dir))
        .unwrap_or_else(ide_core::paths::home);
    let cx = controller.context();
    cx.terminals().read_history(cx.back());
    let mtm = controller.mtm();
    let window = ide_ui_common::workspace_host::WindowId::new(controller.id().get());
    let (view, root) = TerminalView::new(mtm, cx.terminals().views(), window, cwd.clone());
    if let Opening::Kept(bind) = opening {
        bind(view.id());
    }
    if let Some(server) = server {
        view.rejoin(server);
    }
    // A remote workspace's shell runs on its machine, never on this Mac.
    let remote = crate::window::remote_of(controller).filter(|remote| cwd.starts_with(&remote.base));
    // A remote server's tab opens again from its list, not from the window's layout.
    let mirrored_there = remote.is_some() && matches!(opening, Opening::Kept(_));
    if remote.is_some() {
        view.set_remote();
    }
    if let Some(remote) = remote.filter(|_| !matches!(opening, Opening::Kept(_))) {
        let name = server.unwrap_or_else(new_remote_name);
        view.set_remote_name(name);
        let folder = match opening {
            Opening::There(there) => there.to_string_lossy().into_owned(),
            _ => remote.target().folder,
        };
        view.set_program(crate::remote::terminal_program(&remote, name, &folder));
    }
    let banner = DevServerBanner::new(mtm, OfWindow::new(controller));
    let cover = HeldCover::over(mtm, OfWindow::new(controller), &root);
    let content = above(mtm, &banner, &root);
    let restored = controller.restoring().is_restoring();
    if restored {
        let handle = view.handle();
        let back = cx.back();
        ide_ui_common::panel::when_first_shown(&content, move || {
            if let Some(view) = handle.get() {
                let _ = back.with(|cx| wake(cx, &view));
            }
        });
    }
    let tab = controller.tabs().add(TabKind::Terminal, None, t("Terminal"), content);
    cx.terminals().add(view.id(), tab, (&banner, &cover), cwd, cx.back());
    if mirrored_there {
        cx.terminals().set_passing(view.id());
    }
    // A tab opened quietly is in a window behind the one with the keyboard.
    if let Some(window) = controller
        .window()
        .filter(|window| view.window().as_ref() == Some(window))
    {
        window.makeFirstResponder(Some(&view));
    }
    if !restored {
        start(cx, &view);
    }
    view.shown();
    view
}

/// Opens a terminal tab in `cwd` and types `line` into its shell once the shell runs, as a debug adapter's
/// `runInTerminal` asks; the program then belongs to the terminal like any other. `then` gets the shell's process
/// number, or `None` if it did not start.
pub(crate) fn open_running(
    controller: &WindowController,
    cwd: &Path,
    line: String,
    then: impl FnOnce(Option<u32>) + Send + 'static,
) {
    let view = open(controller, Some(cwd), None);
    type_when_started(view.handle(), line, Box::new(then), Instant::now() + TYPE_WAIT);
}

/// Opens a terminal tab in `cwd` that runs the shell command `line` and does not open again after a restart, as the
/// Containers panel's logs and shells; its title is `title`.
pub(crate) fn open_passing(controller: &WindowController, cwd: &Path, title: &str, line: String) {
    let view = open(controller, Some(cwd), None);
    let terminals = controller.context().terminals();
    terminals.set_passing(view.id());
    if let Some(tab) = terminals.tab_of(view.id()) {
        controller.tabs().set_title(tab, title);
    }
    type_when_started(view.handle(), line + "\n", Box::new(|_| {}), Instant::now() + TYPE_WAIT);
}

/// Opens a terminal tab in `cwd` whose shell runs the command `line` once it has started, if there is one, as the
/// iPhone asks; the tab it opened.
pub(crate) fn open_with(controller: &WindowController, cwd: &Path, line: Option<String>) -> Option<TabId> {
    let view = open(controller, Some(cwd), None);
    if let Some(line) = line {
        type_when_started(view.handle(), line + "\n", Box::new(|_| {}), Instant::now() + TYPE_WAIT);
    }
    controller.context().terminals().tab_of(view.id())
}

/// Types `line` into the shell of `terminal` once it has started, trying until `until` and telling the terminal
/// when it gave up.
fn type_when_started(terminal: ViewHandle, line: String, then: Box<dyn FnOnce(Option<u32>) + Send>, until: Instant) {
    let typed = terminal.get().and_then(|view| {
        view.with_session(|session| {
            session.write(line.clone().into_bytes());
            session.leader()
        })
    });
    match typed {
        Some(pid) => then(Some(pid)),
        None if Instant::now() < until && terminal.get().is_some() => {
            crate::util::main_after(Duration::from_millis(100), move || {
                type_when_started(terminal, line, then, until);
            });
        }
        None => {
            if let Some(view) = terminal.get() {
                view.notify(t(
                    "Der Befehl wurde nicht eingegeben, weil das Terminal nicht rechtzeitig startete.",
                ));
            }
            then(None);
        }
    }
}

/// The programs that run in the terminals of `controller`'s window in place of a shell that waits.
pub(crate) fn running_in(controller: &WindowController) -> Vec<String> {
    let open = controller.context().terminals().views().all();
    open.into_iter()
        .filter(|view| view.window_id().get() == controller.id().get())
        .filter_map(|view| {
            view.with_session(|session| match session.foreground() {
                Foreground::Shell(_) | Foreground::Unknown => None,
                Foreground::Agent(agent) => Some(format!("{agent:?}")),
                Foreground::Remote(program) | Foreground::Other(program) => Some(program),
            })
            .flatten()
        })
        .collect()
}

/// The coding agents that run in a terminal of any window, by name, for the question before quitting; one in a terminal
/// the server holds goes on without the app.
pub(crate) fn agents_running(cx: &AppContext) -> Vec<String> {
    let open = cx.terminals().views().all();
    open.into_iter()
        .filter(|view| view.joined().server.is_none())
        .filter_map(|view| {
            view.with_session(|session| match session.foreground() {
                Foreground::Agent(agent) => Some(format!("{agent:?}")),
                _ => None,
            })
            .flatten()
        })
        .collect()
}

/// Starts the shell of restored terminal `view` before it first shows, as the iPhone asks for it; nothing if it runs.
pub(crate) fn wake(cx: &AppContext, view: &TerminalView) {
    if !view.is_started() {
        start(cx, view);
    }
}

/// Starts the shell once the app knows whether it has a server, then as `start_now`; the terminal says so where an
/// outdated server has to restart first, which may still run its shell.
fn start(cx: &AppContext, view: &TerminalView) {
    let handle = view.handle();
    if let Some(why) = cx.server().outdated() {
        view.notify(&why.0);
    }
    crate::server_link::when_settled(cx, move |cx| {
        if let Some(view) = handle.get().filter(|view| !view.is_started()) {
            start_now(cx, &view);
        }
    });
}

/// Starts the shell with the environment of its folder, which may wait for the login shell or run the folder's direnv
/// or mise off the main thread first.
fn start_now(cx: &AppContext, view: &TerminalView) {
    let cwd = view.cwd();
    if let Some(env) = environment_at_once(&cwd) {
        spawn(cx, view, &env);
        return;
    }
    let handle = view.handle();
    let watched = handle.clone();
    let cancel = ide_core::Cancel::new();
    let asked = cancel.clone();
    let back = cx.back();
    let waiting = crate::util::spawn("terminal-environment", move || {
        let env = crate::environment::in_folder_until(&cwd, ENVIRONMENT_WAIT, Some(&asked));
        main_soon(move || {
            // The resolve is over, so the watch for the view's closing ends.
            asked.cancel();
            let Some(view) = handle.get() else { return };
            match env {
                Some(env) => {
                    let _ = back.with(|cx| spawn(cx, &view, &env));
                }
                None => view.notify(&tf(
                    "Das Terminal konnte nicht starten: {}",
                    &[t("Die Umgebung der Login-Shell fehlt.")],
                )),
            }
        });
    });
    match waiting {
        Ok(_) => cancel_when_closed(watched, cancel),
        Err(error) => view.notify(&tf("Das Terminal konnte nicht starten: {}", &[&error.to_string()])),
    }
}

/// Starts the shell of `view` with `env`, through the server's tab where the server keeps them.
fn spawn(cx: &AppContext, view: &TerminalView, env: &[(String, String)]) {
    if !cx.beyond().server_tabs.start_terminal(cx, view, env) {
        view.spawn(env);
    }
}

/// Shows over terminal `id` that its shell starts in the server.
pub(crate) fn show_starting(cx: &AppContext, id: u64) {
    if let Some(cover) = cx.terminals().cover_of(id) {
        cover.starting();
    }
}

/// Shows over terminal `id` that its shell waits for its folder to be trusted.
pub(crate) fn show_locked(cx: &AppContext, id: u64) {
    if let Some(cover) = cx.terminals().cover_of(id) {
        cover.locked();
    }
}

/// Takes what [`show_starting`] or [`show_locked`] showed off terminal `id`.
pub(crate) fn show_started(cx: &AppContext, id: u64) {
    if let Some(cover) = cx.terminals().cover_of(id) {
        cover.hide();
    }
}

/// Cancels `cancel` once `terminal` closed, so that its direnv or mise stop; looks until `cancel` is.
fn cancel_when_closed(terminal: ViewHandle, cancel: ide_core::Cancel) {
    if cancel.is_cancelled() {
        return;
    }
    if terminal.get().is_none() {
        cancel.cancel();
        return;
    }
    crate::util::main_after(Duration::from_millis(500), move || cancel_when_closed(terminal, cancel));
}

/// How long a terminal waits for the disk to say which direnv or mise files apply to its folder.
const FOLDER_WAIT: Duration = Duration::from_millis(100);

/// The environment for `folder`, if it is known and the disk answers in time.
fn environment_at_once(folder: &Path) -> Option<Vec<(String, String)>> {
    let folder = folder.to_path_buf();
    match ide_core::lane::READS.ask_within(FOLDER_WAIT, move || crate::environment::known_in(&folder)) {
        Ok(Answer::Now(known)) => known.flatten(),
        Ok(Answer::Later(_)) | Err(_) => None,
    }
}

/// Starts the shells of `controller`'s terminals again that ended, as those of a remote workspace do with its
/// connection.
pub(crate) fn restart_ended(controller: &WindowController) {
    let Some(login) = crate::environment::get() else { return };
    for view in of_window(controller).iter().filter(|view| view.has_exited()) {
        match environment_at_once(&view.cwd()) {
            Some(env) => view.restart(&env),
            None => view.restart(login),
        }
    }
}

/// The terminals of `controller`'s window, the one in view first, then the newest.
fn of_window(controller: &WindowController) -> Vec<Retained<TerminalView>> {
    let mut views = controller.context().terminals().views().all();
    views.retain(|view| view.window_id().get() == controller.id().get());
    views.sort_by_key(|view| (!in_view(view), std::cmp::Reverse(view.id())));
    views
}

/// Whether `view` shows: in the window tab in front and not behind another view.
fn in_view(view: &TerminalView) -> bool {
    !view.isHiddenOrHasHiddenAncestor() && view.window().is_some_and(|w| crate::window::in_front(&w))
}

/// The tab of the terminal in `controller`'s window whose shell is `pid` or started it, such as a dev server run
/// there.
pub(crate) fn tab_of_process(controller: &WindowController, pid: u32) -> Option<TabId> {
    let terminals = controller.context().terminals();
    // A server's terminal has two: the helper the app's supervisor knows and the shell the server runs.
    let shells: Vec<([u32; 2], TabId)> = of_window(controller)
        .iter()
        .filter_map(|view| {
            let pids = view.with_session(|session| [session.pid(), session.leader()])?;
            Some((pids, terminals.tab_of(view.id())?))
        })
        .collect();
    let mut current = pid;
    for _ in 0..32 {
        if let Some((_, tab)) = shells.iter().find(|(pids, _)| pids.contains(&current)) {
            return Some(*tab);
        }
        current = parent_of(current).filter(|parent| *parent > 1)?;
    }
    None
}

fn parent_of(pid: u32) -> Option<u32> {
    let mut info: libc::proc_bsdinfo = unsafe_zeroed();
    let size = libc::c_int::try_from(std::mem::size_of::<libc::proc_bsdinfo>()).ok()?;
    let pid = libc::c_int::try_from(pid).ok()?;
    // SAFETY: The buffer is a `proc_bsdinfo` of the size passed, which PROC_PIDTBSDINFO fills at most.
    let written = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::from_mut(&mut info).cast(),
            size,
        )
    };
    (written == size).then_some(info.pbi_ppid)
}

fn unsafe_zeroed() -> libc::proc_bsdinfo {
    // SAFETY: `proc_bsdinfo` is plain data of integers and byte arrays, for which all zeros is a valid value.
    unsafe { std::mem::zeroed() }
}

/// The terminal in view in `controller`'s window, else the one opened last: its title and the text on its screen.
pub(crate) fn recent_output(controller: &WindowController) -> Option<(String, String)> {
    let view = of_window(controller).into_iter().next()?;
    let lines = view.with_session(Session::visible_text)?;
    let end = lines
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map_or(0, |n| n + 1);
    Some((view.label(), lines[..end].join("\n")))
}

#[cfg(feature = "selftest")]
pub(crate) mod selftest_probe;

#[cfg(test)]
mod tests {
    use super::parent_of;

    #[test]
    fn a_process_parent_is_the_one_the_system_names() {
        // SAFETY: getppid has no preconditions.
        let parent = unsafe { libc::getppid() };
        assert_eq!(parent_of(std::process::id()), u32::try_from(parent).ok());
    }

    #[test]
    fn a_process_that_does_not_exist_has_no_parent() {
        assert_eq!(parent_of(u32::MAX), None);
        assert_eq!(parent_of(99_999_999), None);
    }
}
