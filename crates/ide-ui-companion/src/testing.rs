//! The app of the unit tests: one host for the whole process whose workspaces, terminals and state each test sets for
//! its own thread, as the tests run side by side.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, mpsc};
use std::thread::ThreadId;

use ide_cloud::InstanceSlot;
use ide_companion::{Forwarded, GitSummary};
use ide_ui_common::back::Back;
use ide_ui_common::workspace_host::{
    AgentStatus, AppEnvHost, FilesHost, IdentityHost, NoticesHost, TabDecorHost, TabId, TabKind, TabsHost, Trust,
    TrustHost, Workspace, WorkspaceId,
};
use ide_ui_terminal::TerminalView;
use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView, NSWindow};

use crate::state::Link;
use crate::store::fake::Fake;
use crate::{Answer, Remote, State, Terminal};

/// A workspace of the test's app.
pub(crate) struct Room {
    id: u64,
    root: Option<PathBuf>,
    trusted: bool,
    remote: bool,
    terminals: Vec<(u64, String, Option<String>)>,
    unsaved: Vec<PathBuf>,
}

impl Room {
    /// Trusted workspace `id` at `root`, local, without terminals.
    pub(crate) fn new(id: u64, root: Option<&Path>) -> Room {
        Room {
            id,
            root: root.map(Path::to_path_buf),
            trusted: true,
            remote: false,
            terminals: Vec::new(),
            unsaved: Vec::new(),
        }
    }

    pub(crate) fn untrusted(mut self) -> Room {
        self.trusted = false;
        self
    }

    pub(crate) fn remote(mut self) -> Room {
        self.remote = true;
        self
    }

    /// With terminal tab `tab` titled `title`, running `running` in place of a waiting shell.
    pub(crate) fn terminal(mut self, tab: u64, title: &str, running: Option<&str>) -> Room {
        (self.terminals).push((tab, title.to_owned(), running.map(str::to_owned)));
        self
    }

    /// With an editor holding unsaved changes of `file`.
    pub(crate) fn unsaved(mut self, file: &Path) -> Room {
        self.unsaved.push(file.to_path_buf());
        self
    }

    pub(crate) fn workspace(&self) -> Workspace {
        Workspace::new(WorkspaceId::new(self.id))
    }
}

#[derive(Default)]
struct Scene {
    rooms: Vec<Room>,
    state: Option<Rc<State>>,
    runs_untrusted: bool,
    heard: Vec<String>,
    opening: bool,
    held: Vec<Box<dyn FnOnce()>>,
}

// SAFETY: a scene is keyed by the id of the thread that made it, and only that thread reads it and removes it.
unsafe impl Send for Scene {}

fn scenes() -> MutexGuard<'static, HashMap<ThreadId, Scene>> {
    static SCENES: OnceLock<Mutex<HashMap<ThreadId, Scene>>> = OnceLock::new();
    (SCENES.get_or_init(Mutex::default).lock()).unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn with_scene<R>(read: impl FnOnce(&mut Scene) -> R) -> R {
    read(scenes().entry(std::thread::current().id()).or_default())
}

fn with_room<R>(workspace: WorkspaceId, read: impl FnOnce(&Room) -> R) -> Option<R> {
    with_scene(|scene| (scene.rooms.iter()).find(|room| room.id == workspace.get()).map(read))
}

fn hear(what: String) {
    with_scene(|scene| scene.heard.push(what));
}

/// The scene of the calling test, which goes when it drops.
pub(crate) struct Stage(());

/// Installs the test's app, as the companion's host and the workspaces' host.
pub(crate) fn install() {
    static APP: App = App;
    crate::host::install(&APP);
    ide_ui_common::workspace_host::install(&APP);
}

/// Installs the test's app and gives the calling test the workspaces `rooms`.
pub(crate) fn stage(rooms: Vec<Room>) -> Stage {
    install();
    with_scene(|scene| {
        *scene = Scene {
            rooms,
            ..Scene::default()
        }
    });
    Stage(())
}

impl Stage {
    /// A state whose link writes to a recorder under `prefix`, which the app hands out from now on.
    pub(crate) fn linked(&self, prefix: &str) -> (Rc<State>, Arc<Fake>) {
        let (fake, store) = Fake::store();
        let slots = std::env::temp_dir().join(format!("companion-tests-{}", std::process::id()));
        let link = Link {
            cloud: store,
            _slot: InstanceSlot::reserve(&slots).expect("a free instance number"),
            record: format!("mac-{prefix}"),
            removal: slots.join(format!("removal-{prefix}-{}", ide_thread::ThreadId::new())),
            mac: "Test Mac".to_owned(),
            prefix: prefix.to_owned(),
        };
        let cx = unlinked();
        let _ = cx.link.set(link);
        cx.enabled.set(true);
        let kept = slots.join(format!("ran-{prefix}-{}", ide_thread::ThreadId::new()));
        crate::commands::keep_ran_in(&cx, crate::taken::read_ran(&kept, 1));
        cx.commands.keeps_at_once.set(true);
        self.hand_out(&cx);
        (cx, fake)
    }

    /// Has the answers and the poll of the test find `cx`.
    pub(crate) fn hand_out(&self, cx: &Rc<State>) {
        with_scene(|scene| scene.state = Some(Rc::clone(cx)));
    }

    /// Lets threads and terminals start in a workspace the user does not trust.
    pub(crate) fn runs_untrusted(&self) {
        with_scene(|scene| scene.runs_untrusted = true);
    }

    /// Has every workspace's folder still be read, or not any more.
    pub(crate) fn opens(&self, opening: bool) {
        with_scene(|scene| scene.opening = opening);
    }

    /// What waits for a workspace's folder.
    pub(crate) fn held(&self) -> Vec<Box<dyn FnOnce()>> {
        with_scene(|scene| std::mem::take(&mut scene.held))
    }

    /// What the app was asked to do, oldest first.
    pub(crate) fn heard(&self) -> Vec<String> {
        with_scene(|scene| scene.heard.clone())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let gone = scenes().remove(&std::thread::current().id());
        drop(gone);
    }
}

/// A state without a link, whose way back is made here and leaked: only the main thread may make or drop one.
pub(crate) fn unlinked() -> Rc<State> {
    let cx = Rc::new(State::default());
    // SAFETY: the marker only makes a way back, which `with_state` follows for the tests.
    let mtm = unsafe { MainThreadMarker::new_unchecked() };
    let back = Back::new(&cx, mtm);
    let _: &Back<State> = Box::leak(Box::new(back.clone()));
    let _ = cx.back.set(back);
    cx
}

/// The state of the calling test's scene.
pub(crate) fn state() -> Option<Rc<State>> {
    with_scene(|scene| scene.state.clone())
}

/// An answer that goes to the test instead of iCloud, and where it arrives.
pub(crate) fn answer() -> (Answer, mpsc::Receiver<Forwarded>) {
    let (sender, receiver) = mpsc::channel();
    let answer = Answer::forwarded(
        &unlinked(),
        move |forwarded| {
            let _ = sender.send(forwarded);
        },
        None,
    );
    (answer, receiver)
}

/// The id the iPhone knows workspace `room` by.
pub(crate) fn id_of(cx: &State, prefix: &str, room: u64) -> String {
    crate::snapshot::workspace_id(cx, prefix, Workspace::new(WorkspaceId::new(room)))
}

/// A folder of its own below the temporary folder, empty, for the test named `name`; installs the test's app, through
/// which git finds its environment.
pub(crate) fn scratch(name: &str) -> PathBuf {
    install();
    ide_core::testing::scratch(&format!("companion-{name}")).keep()
}

/// Runs git with `args` in `dir`, failing the test when it fails; its output.
pub(crate) fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).trim().to_owned()
}

/// A repository in a scratch folder named after `name` with one commit of `a.txt` on `main`, without hooks or signing.
pub(crate) fn repository(name: &str) -> PathBuf {
    let root = scratch(name);
    std::fs::create_dir_all(root.join("hooks")).unwrap();
    std::fs::create_dir_all(root.join("work")).unwrap();
    let hooks = root.join("hooks").display().to_string();
    let work = root.join("work");
    git(&work, &["init", "-q", "-b", "main"]);
    for (key, value) in [
        ("user.name", "Test"),
        ("user.email", "test@example.com"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", hooks.as_str()),
    ] {
        git(&work, &["config", key, value]);
    }
    std::fs::write(work.join("a.txt"), "one\n").unwrap();
    git(&work, &["add", "a.txt"]);
    git(&work, &["commit", "-q", "-m", "first"]);
    work
}

struct App;

impl crate::host::LinkHost for App {
    fn container(&self) -> &str {
        "iCloud.test"
    }
}

impl crate::host::SidebarHost for App {
    fn workspaces(&self) -> Vec<Workspace> {
        with_scene(|scene| scene.rooms.iter().map(Room::workspace).collect())
    }
    fn title(&self, workspace: Workspace) -> String {
        format!("Workspace {}", workspace.id().get())
    }
    fn is_opening(&self, _workspace: Workspace) -> bool {
        with_scene(|scene| scene.opening)
    }

    fn when_opened(&self, _workspace: Workspace, then: Box<dyn FnOnce()>) {
        with_scene(|scene| scene.held.push(then));
    }
}

impl crate::host::PlacesHost for App {
    fn remote(&self, workspace: Workspace) -> Option<Remote> {
        let remote = with_room(workspace.id(), |room| room.remote.then(|| room.root.clone()));
        remote.flatten().map(|base| Remote {
            base: base.unwrap_or_default(),
            host: "server".to_owned(),
            folder: String::new(),
        })
    }
}

impl crate::host::TerminalsHost for App {
    fn terminals(&self, workspace: Workspace) -> Vec<Terminal> {
        let terminals = with_room(workspace.id(), |room| room.terminals.clone()).unwrap_or_default();
        (terminals.into_iter())
            .map(|(tab, title, running)| Terminal {
                tab: TabId::new(tab),
                title,
                status: ide_companion::Status::Idle,
                detail: running.unwrap_or_default(),
            })
            .collect()
    }
    fn terminal_view(&self, _: Workspace, _: TabId) -> Option<Retained<TerminalView>> {
        None
    }
    fn running(&self, workspace: Workspace, tab: TabId) -> Option<String> {
        with_room(workspace.id(), |room| {
            (room.terminals.iter())
                .find(|(id, _, _)| *id == tab.get())
                .and_then(|(_, _, running)| running.clone())
        })
        .flatten()
    }
    fn open_terminal(&self, workspace: Workspace, cwd: &Path, command: Option<String>) -> Option<TabId> {
        hear(format!(
            "open terminal {} {} {command:?}",
            workspace.id().get(),
            cwd.display()
        ));
        Some(TabId::new(90))
    }
}

impl crate::host::SummariesHost for App {
    fn git(&self, _: Workspace) -> Option<GitSummary> {
        None
    }
    fn refresh_git(&self, workspace: Workspace) {
        hear(format!("refresh git {}", workspace.id().get()));
    }
    fn unsaved_below(&self, root: &Path) -> Vec<PathBuf> {
        with_scene(|scene| {
            (scene.rooms.iter())
                .flat_map(|room| room.unsaved.iter())
                .filter(|file| file.starts_with(root))
                .cloned()
                .collect()
        })
    }
}

impl crate::host::TrustPolicyHost for App {
    fn folder_trusted(&self, workspace: Workspace, _folder: &Path) -> bool {
        workspace.is_trusted()
    }
    fn runs_untrusted(&self) -> bool {
        with_scene(|scene| scene.runs_untrusted)
    }
}

impl crate::host::AccountsHost for App {
    fn use_account(&self, _harness: ide_session::accounts::Harness, _id: &str) {}
    fn read_usage(&self, _account: &ide_session::accounts::Account) {}
}

impl crate::host::ExtrasHost for App {}

impl IdentityHost for App {
    fn is_open(&self, workspace: WorkspaceId) -> bool {
        with_room(workspace, |_| ()).is_some()
    }
    fn frontmost(&self) -> Option<WorkspaceId> {
        with_scene(|scene| scene.rooms.first().map(|room| WorkspaceId::new(room.id)))
    }
    fn ns_window(&self, _: WorkspaceId) -> Option<Retained<NSWindow>> {
        None
    }
    fn project_root(&self, workspace: WorkspaceId) -> Option<PathBuf> {
        with_room(workspace, |room| room.root.clone()).flatten()
    }
}

impl TrustHost for App {
    fn is_trusted(&self, workspace: WorkspaceId) -> bool {
        with_room(workspace, |room| room.trusted).unwrap_or(false)
    }
    fn ask_trust_again(&self, _: WorkspaceId) {}
}

impl TabsHost for App {
    fn add_tab(&self, _: WorkspaceId, _: TabKind, _: Option<String>, _: &str, _: Retained<NSView>) -> Option<TabId> {
        None
    }
    fn add_preview_tab(
        &self,
        _: WorkspaceId,
        _: TabKind,
        _: Option<String>,
        _: &str,
        _: Retained<NSView>,
    ) -> Option<TabId> {
        None
    }
    fn keep_tab(&self, _: WorkspaceId, _: TabId) {}
    fn select_tab_with_key(&self, _: WorkspaceId, _: &str) -> bool {
        false
    }
    fn set_tab_title(&self, _: WorkspaceId, _: TabId, _: &str) {}
    fn select_tab(&self, _: WorkspaceId, _: TabId) {}
    fn close_tab(&self, workspace: WorkspaceId, tab: TabId) {
        hear(format!("close {} {}", workspace.get(), tab.get()));
    }
    fn selected_tab(&self, _: WorkspaceId) -> Option<TabId> {
        None
    }
    fn tab_with_key(&self, _: WorkspaceId, _: &str) -> Option<TabId> {
        None
    }
    fn rekey_tab(&self, _: WorkspaceId, _: TabId, _: Option<String>) {}
    fn holds_tab(&self, _: WorkspaceId, _: TabId) -> bool {
        false
    }
}

impl TabDecorHost for App {
    fn set_tab_status(&self, _: WorkspaceId, _: TabId, _: AgentStatus) {}
    fn set_tab_tint(&self, _: WorkspaceId, _: TabId, _: &NSColor) {}
    fn set_tab_four_colours(&self, _: WorkspaceId, _: TabId, _: [Retained<NSColor>; 4]) {}
}

impl NoticesHost for App {
    fn show_notice(&self, _: WorkspaceId, _: &str) {}
    fn refresh_activity(&self, _: WorkspaceId) {}
}

impl FilesHost for App {
    fn open_file(&self, _: WorkspaceId, _: &Path) {}
}

impl AppEnvHost for App {
    fn environment(&self, _: std::time::Duration) -> Option<Vec<(String, String)>> {
        Some(std::env::vars().collect())
    }
}
