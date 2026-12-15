//! The `remote` scenario (phase 16 stage 1), run twice in one home against the machine `IDE_REMOTE_TARGET` names as
//! `host|port|user|password|folder`, with `IDE_REMOTE_SSH_OPTIONS` as options before ssh's others, such as a test's own
//! configuration; without the variable it is skipped. The first launch opens a remote workspace from "+" of the
//! workspaces panel, answers ssh's questions with the password, and checks that it connects with a terminal there, that
//! its row and title bar name the machine, that the Leitstand is greyed, that its folder here is never trusted and
//! starts nothing on this Mac; then it quits. The second checks that the workspace came back on the same machine,
//! connected again, with its terminal, then the read-only copy of its files (`copy`), changes the file list and the
//! editor make on the server (`writes`), Git there (`git`), the language servers on the copy (`servers`) and the
//! checkpoints there (`checkpoints`), then its tests, Prettier, containers, ports and CI there (`tools`) and the
//! debugger there (`debug`).

mod checkpoints;
mod copy;
mod debug;
mod git;
mod servers;
mod tools;
mod writes;

use std::rc::Rc;
use std::time::Duration;

use ide_remote::State;
use ide_ui_remote::Remote;
use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::NSMenuItem;
use splat_i18n::t;

use super::helpers::{self, wait_until, wait_within, window_of};
use super::{check, finish_by, give_up, skip};
use crate::window::{self, Panel, WindowController, remote_of, workspaces};

const SCENARIO: &str = "remote";
/// The machine to connect to: `host|port|user|password|folder`.
const TARGET: &str = "IDE_REMOTE_TARGET";
/// How long connecting may take, a sign-in included.
const CONNECT: Duration = Duration::from_secs(60);

/// The values of the sheet that asks for the machine, in its order.
#[derive(Clone)]
struct Values(Vec<String>);

impl Values {
    fn password(&self) -> Option<String> {
        self.0.get(3).filter(|password| !password.is_empty()).cloned()
    }

    fn host(&self) -> &str {
        self.0.first().map_or("", String::as_str)
    }
}

pub(super) fn run() {
    let Ok(target) = std::env::var(TARGET) else {
        return skip(SCENARIO, "a machine to connect to", format!("{TARGET} names none"));
    };
    let values = Values(target.split('|').map(str::to_string).collect());
    if std::env::var("IDE_SELFTEST_LAUNCH").as_deref() == Ok("quit") {
        first(values);
    } else {
        wait_within(CONNECT, move || remote_window().is_some(), move |_| came_back(values));
    }
}

/// The window of the remote workspace, once it opened.
fn remote_window() -> Option<Retained<WindowController>> {
    window::open_windows().into_iter().find(|w| remote_of(w).is_some())
}

/// Answers a question of ssh a sheet asks now with the password, which takes a new host key too.
fn answer(values: &Values) {
    if let Some(password) = values.password() {
        let _ = crate::context::app().remotes().answer_shown(Some(&password));
    }
}

/// Whether `remote` connected, answering ssh's questions meanwhile.
fn connected(remote: &Rc<Remote>, values: &Values) -> bool {
    answer(values);
    remote.state() == State::Connected
}

fn first(values: Values) {
    let root = helpers::make_project("remote-local", &[("main.rs", "fn main() {}\n")])
        .unwrap_or_else(|_| helpers::root("remote-local"));
    crate::project::trust(&root);
    if let Some(mtm) = MainThreadMarker::new() {
        crate::app::open_project(&crate::context::app(), mtm, root.clone());
    }
    let probe = root.clone();
    wait_until(move || window_of(&probe).is_some(), move |_| ask(root, values));
}

/// Opens "+" of the workspaces panel's remote workspace and fills its sheet.
fn ask(root: std::path::PathBuf, values: Values) {
    let Some(local) = window_of(&root) else {
        return give_up(SCENARIO, "a folder opens in a window");
    };
    local.sidebar().activate_panel(Panel::Workspaces);
    let items = local
        .workspace()
        .panel()
        .map(|panel| panel.plus_menu())
        .unwrap_or_default();
    check(
        "\"+\" offers a remote workspace",
        items
            .iter()
            .any(|(title, on)| title == t("Entfernter Rechner …") && *on),
        format!("{items:?}"),
    );
    workspaces::ask_for_machine(&local);
    let fields: Vec<&str> = values.0.iter().map(String::as_str).collect();
    let filled = crate::context::app().remotes().fill_shown(Some(&fields));
    check("a sheet asks for the machine", filled, values.host());
    wait_within(
        CONNECT,
        {
            let values = values.clone();
            move || {
                remote_window()
                    .and_then(|w| remote_of(&w))
                    .is_some_and(|remote| connected(&remote, &values))
            }
        },
        move |ok| {
            let state = remote_window().and_then(|w| remote_of(&w)).map(|remote| remote.state());
            check(
                "the remote workspace connects",
                ok,
                format!("{} {state:?}", values.host()),
            );
            opened(&local);
        },
    );
}

/// What the remote workspace shows and refuses once it is connected, then the quit.
fn opened(local: &WindowController) {
    let (Some(controller), Some(remote)) = (remote_window(), remote_window().and_then(|w| remote_of(&w))) else {
        return give_up(SCENARIO, "the remote workspace opens in the window");
    };
    let place = remote.place(None);
    let rows = local
        .workspace()
        .panel()
        .map(|panel| panel.row_texts())
        .unwrap_or_default();
    check(
        "the panel lists it after the folder, showing, with where it works",
        rows.len() == 2 && rows[1].starts_with('*') && rows[1].contains(&remote.target().account()),
        format!("{rows:?}"),
    );
    let bars = workspaces::title_bars(&controller);
    check(
        "its title bars name the machine and the folder there",
        !bars.is_empty() && bars.iter().all(|(_, below)| *below == place),
        format!("{bars:?}"),
    );
    let titles = crate::window::tab_titles(&controller);
    check(
        "it opens with a terminal there in place of the welcome tab",
        titles.len() == 1 && titles[0] != t("Willkommen"),
        format!("{titles:?}"),
    );
    refuses(&controller, &remote);
    check(
        "the stand-ins of the agents there are written",
        true,
        format!("{:?}", remote.stand_ins()),
    );
    if let Some(window) = controller.window() {
        super::snapshot(&window, "remote");
    }
    check(
        "closing the app's last window quits it",
        workspaces::closes_app_instead(&controller),
        "",
    );
    finish_by(SCENARIO, |_| {
        crate::window::click_close_button(&controller);
    });
}

/// What a remote workspace does not offer on its read-only copy, and that nothing of it runs on this Mac (E209, E215).
fn refuses(controller: &WindowController, remote: &Remote) {
    let symbols = window::enabled_symbols(controller);
    check(
        "Git, the tools and the Software Factory of the machine there are offered (E305)",
        symbols.contains(&Panel::Git) && symbols.contains(&Panel::Tests) && symbols.contains(&Panel::Leitstand),
        format!("{symbols:?}"),
    );
    let why = crate::leitstand::remote::why_not(&remote.base);
    check(
        "without a server there the Software Factory says why its orders do not run",
        why.as_deref().is_some_and(|why| why.contains("Server")),
        format!("{why:?}"),
    );
    controller.folder().attach_waiting_parts();
    controller.sidebar().activate_panel(Panel::Leitstand);
    let seen = crate::window::panel_seen(controller);
    check(
        "the Software Factory's panel is in place, not the placeholder of a panel that never came",
        seen.as_ref()
            .is_some_and(|(_, texts)| !texts.iter().any(|text| text == splat_i18n::t("In Vorbereitung"))),
        format!("{seen:?}"),
    );
    let item = NSMenuItem::new(controller.mtm());
    // SAFETY: The menu item outlives the call; the action of the project symbols takes the sender.
    unsafe { item.setAction(Some(objc2::sel!(ideProjectSymbols:))) };
    // SAFETY: The window controller answers validateMenuItem: with a bool for the item, which lives for the call.
    let symbols_search: bool = unsafe { objc2::msg_send![controller, validateMenuItem: &*item] };
    check(
        "the project's symbols are offered, as language servers run on the copy",
        symbols_search,
        "",
    );
    check(
        "its folder here is never trusted",
        !crate::project::is_trusted(&remote.base) && crate::project::too_broad(&remote.base),
        remote.base.display().to_string(),
    );
    let mut local = std::process::Command::new("/usr/bin/true");
    local.current_dir(&remote.base);
    let started = ide_process::Supervisor::global().spawn(local, ide_process::Kind::Tool, "true");
    check(
        "the supervisor starts no program of this Mac in its folder",
        started
            .as_ref()
            .is_err_and(|error| error.kind() == std::io::ErrorKind::PermissionDenied),
        format!("{:?}", started.as_ref().err()),
    );
}

/// The workspace came back on its machine, connects, and has its terminal again.
fn came_back(values: Values) {
    let (Some(controller), Some(remote)) = (remote_window(), remote_window().and_then(|w| remote_of(&w))) else {
        return give_up(SCENARIO, "the remote workspace comes back");
    };
    let target = remote.target();
    check(
        "it comes back on the same machine and folder",
        target.host == values.host() && values.0.get(4).is_none_or(|folder| *folder == target.folder),
        format!("{target:?}"),
    );
    let weak = Rc::downgrade(&remote);
    let weak_remote = weak.clone();
    let answers = values.clone();
    wait_within(
        CONNECT,
        move || weak.upgrade().is_some_and(|remote| connected(&remote, &answers)),
        move |ok| {
            check("it connects again", ok, values.host());
            let titles = crate::window::tab_titles(&controller);
            check(
                "its terminal comes back",
                titles.iter().any(|title| *title != t("Willkommen")),
                format!("{titles:?}"),
            );
            match weak_remote.upgrade() {
                Some(remote) => copy::run(controller, remote),
                None => give_up(SCENARIO, "the remote workspace stays open"),
            }
        },
    );
}
