//! A workspace as the UI crates reach it (E99, G6 of phase 15): a handle by the workspace's id, whose calls the app
//! answers through the `WorkspaceHost` it installs, so that no UI crate holds a window, a workspace or the app's state.
//! A workspace is a folder with its own tab group; in Dango one folder window (E202), in Tapa one entry of a window's
//! sidebar. What only Dango's windows have, its panels and inspector, is in [`crate::workbench`].

use std::path::{Path, PathBuf};

use objc2::MainThreadMarker;
use objc2::rc::Retained;
use objc2_app_kit::{NSColor, NSView, NSWindow};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabKind {
    /// A terminal session with its panes.
    Terminal,
    Agent,
    /// A web page.
    Browser,
    /// A file of the workspace in a tab that asks before it closes unsaved, whatever shows it.
    File,
    /// The output of an agent's background task, or a log.
    Log,
    /// The page a window without a tab shows.
    Welcome,
    Editor,
    /// Two versions of a file side by side.
    Diff,
    /// A plan an agent asks to approve, as a document to comment on.
    Plan,
    /// A document as it reads, beside its editor: Markdown rendered, or a PDF file.
    Preview,
    /// A debug console.
    Console,
    /// The Software Factory: every work order of the folder.
    Leitstand,
    /// One work order with its timeline and evidence.
    Order,
    /// What a server runs by a schedule, with its runs.
    Automation,
    /// What waits, runs and comes next in every project, in a tab the user cannot close.
    Overview,
    /// A mail, message or entry an agent wrote for the user to read, change and send.
    Draft,
    /// The threads and orders of every project.
    Tasks,
}

impl TabKind {
    /// The SF Symbol its tabs show.
    pub fn symbol(self) -> &'static str {
        match self {
            TabKind::Terminal => "terminal",
            TabKind::Agent => "sparkle",
            TabKind::Browser => "globe",
            TabKind::File | TabKind::Editor => "doc.text",
            TabKind::Log => "doc.plaintext",
            TabKind::Welcome => "house",
            TabKind::Diff => "plusminus",
            TabKind::Plan => "list.bullet.clipboard",
            TabKind::Preview => "eye",
            TabKind::Console => "ladybug",
            TabKind::Leitstand => crate::util::FACTORY_SYMBOL,
            TabKind::Order => "wrench.and.screwdriver",
            TabKind::Automation => "clock.arrow.2.circlepath",
            TabKind::Overview => "tray",
            TabKind::Draft => "envelope",
            TabKind::Tasks => "checklist",
        }
    }
}

/// The state of an agent tab, which its tab and the workspace's row in the sidebar show.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AgentStatus {
    /// Nothing runs and nothing waits.
    #[default]
    Idle,
    /// A turn, a subagent or background work runs.
    Running,
    /// The agent waits for the user's answer, such as an approval.
    Waiting,
    /// The session could not start or ended with an error.
    Failed,
    /// A turn ended while the user looked elsewhere.
    Attention,
}

/// What a workspace is: whether it is open, which one is in front, its base path and its window.
pub trait IdentityHost {
    /// Whether the workspace is open and not closing.
    fn is_open(&self, workspace: WorkspaceId) -> bool;
    /// The workspace in front, where menu commands act.
    fn frontmost(&self) -> Option<WorkspaceId>;
    /// The AppKit window that shows the workspace, for sheets and alerts.
    fn ns_window(&self, workspace: WorkspaceId) -> Option<Retained<NSWindow>>;
    /// The workspace's base path.
    fn project_root(&self, workspace: WorkspaceId) -> Option<PathBuf>;
    /// What the workspace opened, which is its base path too.
    fn project(&self, workspace: WorkspaceId) -> Option<PathBuf> {
        self.project_root(workspace)
    }
}

/// The user's trust in a workspace: in Dango in the folder on disk, in Tapa in the app's state.
pub trait TrustHost {
    fn is_trusted(&self, workspace: WorkspaceId) -> bool;
    /// [`TrustHost::is_trusted`] as last known, for what only shows it; nothing may start a program by it.
    fn shows_trusted(&self, workspace: WorkspaceId) -> bool {
        self.is_trusted(workspace)
    }
    fn ask_trust_again(&self, workspace: WorkspaceId);
}

pub trait TabsHost {
    /// Adds `view` as a tab; its id, or `None` once the workspace closed.
    fn add_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId>;
    /// Adds `view` as the workspace's preview tab, which the next preview replaces unless the user keeps it; a plain
    /// tab where the user turned previews off.
    fn add_preview_tab(
        &self,
        workspace: WorkspaceId,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId>;
    /// Turns the preview tab `tab` into one that stays; any other tab stays as it is.
    fn keep_tab(&self, workspace: WorkspaceId, tab: TabId);
    /// Brings the tab whose key is `key` to the front; whether there is one.
    fn select_tab_with_key(&self, workspace: WorkspaceId, key: &str) -> bool;
    fn set_tab_title(&self, workspace: WorkspaceId, tab: TabId, title: &str);
    fn select_tab(&self, workspace: WorkspaceId, tab: TabId);
    fn close_tab(&self, workspace: WorkspaceId, tab: TabId);
    /// Closes `tab` as what it shows asks for it, not the user, such as a page that closes itself.
    fn tab_closes_itself(&self, workspace: WorkspaceId, tab: TabId) {
        self.close_tab(workspace, tab);
    }
    fn selected_tab(&self, workspace: WorkspaceId) -> Option<TabId>;
    fn tab_with_key(&self, workspace: WorkspaceId, key: &str) -> Option<TabId>;
    /// Knows `tab` by `key` from now on, as after its file was saved under another name.
    fn rekey_tab(&self, workspace: WorkspaceId, tab: TabId, key: Option<String>);
    /// Whether `tab` is still open, also while its view is out of every window as the window of a workspace off
    /// screen went.
    fn holds_tab(&self, workspace: WorkspaceId, tab: TabId) -> bool;
}

/// How a tab shows the state and the colour of what it holds.
pub trait TabDecorHost {
    /// Shows `status` on `tab` and in the workspace's row of the sidebar.
    fn set_tab_status(&self, workspace: WorkspaceId, tab: TabId, status: AgentStatus);
    fn set_tab_tint(&self, workspace: WorkspaceId, tab: TabId, color: &NSColor);
    /// Gives the symbol of `tab` the colours of its left, top, right and bottom point instead of a tint.
    fn set_tab_four_colours(&self, workspace: WorkspaceId, tab: TabId, colors: [Retained<NSColor>; 4]);
}

/// What a workspace tells the user beside its tabs.
pub trait NoticesHost {
    /// Shows `text` briefly over the workspace and has VoiceOver read it.
    fn show_notice(&self, workspace: WorkspaceId, text: &str);
    /// The sidebar reads the workspace's running work again.
    fn refresh_activity(&self, workspace: WorkspaceId);
}

pub trait FilesHost {
    /// Opens `path` where the user reads files.
    fn open_file(&self, workspace: WorkspaceId, path: &Path);
}

/// What the app knows beside its workspaces.
pub trait AppEnvHost {
    /// The login shell's environment, waiting up to `wait` for it; any thread may ask.
    fn environment(&self, wait: std::time::Duration) -> Option<Vec<(String, String)>>;

    /// The environment of a process working in `folder`: the login shell's with what the folder's direnv or mise
    /// files add, where the app evaluates them, waiting up to `wait` for the login shell. It may run those tools, so
    /// only off the main thread; `None` as well once `cancel` is, which stops those tools.
    fn environment_in(
        &self,
        folder: &std::path::Path,
        wait: std::time::Duration,
        cancel: Option<&ide_core::Cancel>,
    ) -> Option<Vec<(String, String)>> {
        let _ = (folder, cancel);
        self.environment(wait)
    }
}

/// What the UI crates ask of a workspace, answered by the app for the workspace with the given id.
pub trait WorkspaceHost:
    IdentityHost + TrustHost + TabsHost + TabDecorHost + NoticesHost + FilesHost + AppEnvHost
{
}

impl<T> WorkspaceHost for T where
    T: IdentityHost + TrustHost + TabsHost + TabDecorHost + NoticesHost + FilesHost + AppEnvHost
{
}

crate::host_slot! {
    /// Makes `host` the app the workspaces belong to; once, before the first workspace opens.
    pub fn install(WorkspaceHost);
    fn host() expects "the app installs its workspace host before the first workspace opens";
}

/// The login shell's environment, waiting up to `wait` for it; empty when it did not come.
pub fn environment(wait: std::time::Duration) -> Vec<(String, String)> {
    host().environment(wait).unwrap_or_default()
}

/// The environment of a process working in `folder`, as [`AppEnvHost::environment_in`] has it; empty when the login
/// shell's did not come or `cancel` stopped it, as when what asked went away. Only off the main thread.
pub fn environment_in(
    folder: &std::path::Path,
    wait: std::time::Duration,
    cancel: Option<&ide_core::Cancel>,
) -> Vec<(String, String)> {
    host().environment_in(folder, wait, cancel).unwrap_or_default()
}

/// The login shell's environment, waiting up to `wait` for it; `None` while it is not known.
pub fn try_environment(wait: std::time::Duration) -> Option<Vec<(String, String)>> {
    host().environment(wait)
}

/// The number the app gives a window; never reused while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// The id the app's registry of windows handed out as `number`.
    pub const fn new(number: u64) -> WindowId {
        WindowId(number)
    }

    /// The number under which the app keeps the window.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// The number the app gives a workspace; never reused while the app runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WorkspaceId(u64);

impl WorkspaceId {
    /// The id the app handed out as `number`.
    pub const fn new(number: u64) -> WorkspaceId {
        WorkspaceId(number)
    }

    /// The number under which the app keeps the workspace.
    pub const fn get(self) -> u64 {
        self.0
    }
}

/// A tab of a workspace, by the id the workspace gave it when it was added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct TabId(u64);

impl TabId {
    /// The tab the workspace numbered `number`.
    pub const fn new(number: u64) -> TabId {
        TabId(number)
    }

    /// The number under which the workspace keeps the tab.
    pub const fn get(self) -> u64 {
        self.0
    }

    /// The tab whose number a view or menu item carries as its tag; none for a tag no tab has.
    pub fn from_tag(tag: isize) -> Option<TabId> {
        u64::try_from(tag).ok().map(TabId)
    }

    pub fn tag(self) -> isize {
        isize::try_from(self.0).unwrap_or(isize::MAX)
    }
}

/// A workspace by its id, which stays valid as a value after the workspace closed; the app then ignores its calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Workspace(WorkspaceId);

impl Workspace {
    pub fn new(id: WorkspaceId) -> Workspace {
        Workspace(id)
    }

    /// The workspace in front, where menu commands act.
    pub fn frontmost() -> Option<Workspace> {
        host().frontmost().map(Workspace)
    }

    /// The workspace if it is still open.
    pub fn open(id: WorkspaceId) -> Option<Workspace> {
        host().is_open(id).then_some(Workspace(id))
    }

    pub fn id(self) -> WorkspaceId {
        self.0
    }

    /// Whether the workspace is open and not closing.
    pub fn is_open(self) -> bool {
        host().is_open(self.0)
    }

    /// The workspace while it is open, as a weak reference loads its object.
    pub fn load(self) -> Option<Workspace> {
        self.is_open().then_some(self)
    }

    /// The main-thread marker, which every workspace call needs.
    #[expect(clippy::expect_used, reason = "a workspace is made and used on the main thread only")]
    pub fn mtm(self) -> MainThreadMarker {
        MainThreadMarker::new().expect("workspaces live on the main thread")
    }

    /// The AppKit window that shows the workspace, for sheets and alerts.
    pub fn window(self) -> Option<Retained<NSWindow>> {
        host().ns_window(self.0)
    }

    /// The workspace's base path.
    pub fn project_root(self) -> Option<PathBuf> {
        host().project_root(self.0)
    }

    /// What the workspace opened, which is its base path too.
    pub fn project(self) -> Option<PathBuf> {
        host().project(self.0)
    }
}

pub trait Trust: AsWorkspace {
    fn is_trusted(&self) -> bool {
        host().is_trusted(self.as_workspace().0)
    }

    /// [`TrustHost::shows_trusted`].
    fn shows_trusted(&self) -> bool {
        host().shows_trusted(self.as_workspace().0)
    }

    fn ask_trust_again(&self) {
        host().ask_trust_again(self.as_workspace().0);
    }
}

impl Trust for Workspace {}

pub trait Tabs: AsWorkspace {
    /// Adds `view` as a tab; its id, or `None` once the workspace closed.
    fn add_tab(&self, kind: TabKind, key: Option<String>, title: &str, view: Retained<NSView>) -> Option<TabId> {
        host().add_tab(self.as_workspace().0, kind, key, title, view)
    }

    /// Adds `view` as the workspace's preview tab; its id, or `None` once the workspace closed.
    fn add_preview_tab(
        &self,
        kind: TabKind,
        key: Option<String>,
        title: &str,
        view: Retained<NSView>,
    ) -> Option<TabId> {
        host().add_preview_tab(self.as_workspace().0, kind, key, title, view)
    }

    /// Turns the preview tab `tab` into one that stays.
    fn keep_tab(&self, tab: TabId) {
        host().keep_tab(self.as_workspace().0, tab);
    }

    /// Brings the tab whose key is `key` to the front; whether there is one.
    fn select_tab(&self, key: &str) -> bool {
        host().select_tab_with_key(self.as_workspace().0, key)
    }

    fn set_tab_title(&self, tab: TabId, title: &str) {
        host().set_tab_title(self.as_workspace().0, tab, title);
    }

    fn select_tab_by_id(&self, tab: TabId) {
        host().select_tab(self.as_workspace().0, tab);
    }

    fn close_tab(&self, tab: TabId) {
        host().close_tab(self.as_workspace().0, tab);
    }

    /// Closes `tab` as what it shows asks for it, not the user.
    fn tab_closes_itself(&self, tab: TabId) {
        host().tab_closes_itself(self.as_workspace().0, tab);
    }

    fn selected_tab(&self) -> Option<TabId> {
        host().selected_tab(self.as_workspace().0)
    }

    fn tab_with_key(&self, key: &str) -> Option<TabId> {
        host().tab_with_key(self.as_workspace().0, key)
    }

    /// Knows `tab` by `key` from now on, as after its file was saved under another name.
    fn rekey_tab(&self, tab: TabId, key: Option<String>) {
        host().rekey_tab(self.as_workspace().0, tab, key);
    }

    /// Whether `tab` is still open, also while its view is out of every window.
    fn holds_tab(&self, tab: TabId) -> bool {
        host().holds_tab(self.as_workspace().0, tab)
    }
}

impl Tabs for Workspace {}

/// How a tab shows the state and the colour of what it holds.
pub trait TabDecor: AsWorkspace {
    /// Shows `status` on `tab` and in the workspace's row of the sidebar.
    fn set_tab_status(&self, tab: TabId, status: AgentStatus) {
        host().set_tab_status(self.as_workspace().0, tab, status);
    }

    fn set_tab_tint(&self, tab: TabId, color: &NSColor) {
        host().set_tab_tint(self.as_workspace().0, tab, color);
    }

    /// Gives the symbol of `tab` the colours of its left, top, right and bottom point instead of a tint.
    fn set_tab_four_colours(&self, tab: TabId, colors: [Retained<NSColor>; 4]) {
        host().set_tab_four_colours(self.as_workspace().0, tab, colors);
    }
}

impl TabDecor for Workspace {}

/// What a workspace tells the user beside its tabs.
pub trait Notices: AsWorkspace {
    /// Shows `text` briefly over the workspace and has VoiceOver read it.
    fn show_notice(&self, text: &str) {
        host().show_notice(self.as_workspace().0, text);
    }

    /// The sidebar reads the workspace's running work again.
    fn refresh_activity(&self) {
        host().refresh_activity(self.as_workspace().0);
    }
}

impl Notices for Workspace {}

pub trait Files: AsWorkspace {
    /// Opens `path` where the user reads files.
    fn open_file(&self, path: &Path) {
        host().open_file(self.as_workspace().0, path);
    }
}

impl Files for Workspace {}

/// What names a workspace.
pub trait AsWorkspace {
    fn as_workspace(&self) -> Workspace;
}

impl AsWorkspace for Workspace {
    fn as_workspace(&self) -> Workspace {
        *self
    }
}

impl<T: AsWorkspace + ?Sized> AsWorkspace for Retained<T> {
    fn as_workspace(&self) -> Workspace {
        (**self).as_workspace()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Mutex, OnceLock};

    use super::*;

    /// Workspace 1 is open at `/work` and trusted, every other one closed; it keeps the calls it got.
    #[derive(Default)]
    struct Fake {
        calls: Mutex<Vec<String>>,
    }

    impl Fake {
        fn heard(&self, call: String) {
            self.calls.lock().unwrap().push(call);
        }
    }

    impl IdentityHost for Fake {
        fn is_open(&self, workspace: WorkspaceId) -> bool {
            workspace.get() == 1
        }
        fn frontmost(&self) -> Option<WorkspaceId> {
            Some(WorkspaceId::new(1))
        }
        fn ns_window(&self, _: WorkspaceId) -> Option<Retained<NSWindow>> {
            None
        }
        fn project_root(&self, workspace: WorkspaceId) -> Option<PathBuf> {
            self.is_open(workspace).then(|| PathBuf::from("/work"))
        }
    }

    impl TrustHost for Fake {
        fn is_trusted(&self, workspace: WorkspaceId) -> bool {
            workspace.get() == 1
        }
        fn ask_trust_again(&self, workspace: WorkspaceId) {
            self.heard(format!("ask {}", workspace.get()));
        }
    }

    impl TabsHost for Fake {
        fn add_tab(
            &self,
            _: WorkspaceId,
            _: TabKind,
            _: Option<String>,
            _: &str,
            _: Retained<NSView>,
        ) -> Option<TabId> {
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
        fn keep_tab(&self, workspace: WorkspaceId, tab: TabId) {
            self.heard(format!("keep {} {}", workspace.get(), tab.get()));
        }
        fn select_tab_with_key(&self, workspace: WorkspaceId, key: &str) -> bool {
            self.heard(format!("select {} {key}", workspace.get()));
            true
        }
        fn set_tab_title(&self, workspace: WorkspaceId, tab: TabId, title: &str) {
            self.heard(format!("title {} {} {title}", workspace.get(), tab.get()));
        }
        fn select_tab(&self, _: WorkspaceId, _: TabId) {}
        fn close_tab(&self, _: WorkspaceId, _: TabId) {}
        fn selected_tab(&self, _: WorkspaceId) -> Option<TabId> {
            None
        }
        fn tab_with_key(&self, _: WorkspaceId, _: &str) -> Option<TabId> {
            None
        }
        fn rekey_tab(&self, workspace: WorkspaceId, tab: TabId, key: Option<String>) {
            self.heard(format!("rekey {} {} {key:?}", workspace.get(), tab.get()));
        }
        fn holds_tab(&self, _: WorkspaceId, tab: TabId) -> bool {
            tab.get() == 4
        }
    }

    impl TabDecorHost for Fake {
        fn set_tab_status(&self, workspace: WorkspaceId, tab: TabId, status: AgentStatus) {
            self.heard(format!("status {} {} {status:?}", workspace.get(), tab.get()));
        }
        fn set_tab_tint(&self, _: WorkspaceId, _: TabId, _: &NSColor) {}
        fn set_tab_four_colours(&self, _: WorkspaceId, _: TabId, _: [Retained<NSColor>; 4]) {}
    }

    impl NoticesHost for Fake {
        fn show_notice(&self, _: WorkspaceId, _: &str) {}
        fn refresh_activity(&self, _: WorkspaceId) {}
    }

    impl FilesHost for Fake {
        fn open_file(&self, _: WorkspaceId, _: &Path) {}
    }

    impl AppEnvHost for Fake {
        fn environment(&self, _: std::time::Duration) -> Option<Vec<(String, String)>> {
            None
        }
    }

    fn fake() -> &'static Fake {
        static FAKE: OnceLock<Fake> = OnceLock::new();
        let fake = FAKE.get_or_init(Fake::default);
        install(fake);
        fake
    }

    #[test]
    fn a_closed_workspace_stays_a_value_but_loads_as_none() {
        fake();
        let closed = Workspace::new(WorkspaceId::new(2));
        assert!(closed.load().is_none());
        assert!(Workspace::open(closed.id()).is_none());
        let open = Workspace::frontmost().unwrap();
        assert_eq!(open.load(), Some(open));
        assert_eq!(
            open.project(),
            Some(PathBuf::from("/work")),
            "what it opened is its base path"
        );
        assert!(open.is_trusted() && !closed.is_trusted());
    }

    #[test]
    fn calls_reach_the_host_with_the_workspace_they_name() {
        let fake = fake();
        let open = Workspace::new(WorkspaceId::new(1));
        assert!(open.select_tab("agent:3"));
        open.set_tab_title(TabId::new(4), "Fix it");
        open.set_tab_status(TabId::new(4), AgentStatus::Waiting);
        open.ask_trust_again();
        open.keep_tab(TabId::new(4));
        open.rekey_tab(TabId::new(4), Some("/work/b.rs".into()));
        assert!(open.holds_tab(TabId::new(4)) && !open.holds_tab(TabId::new(5)));
        let calls = fake.calls.lock().unwrap().clone();
        for call in [
            "select 1 agent:3",
            "title 1 4 Fix it",
            "status 1 4 Waiting",
            "ask 1",
            "keep 1 4",
            "rekey 1 4 Some(\"/work/b.rs\")",
        ] {
            assert!(calls.iter().any(|c| c == call), "{call} in {calls:?}");
        }
        assert!(
            environment(std::time::Duration::ZERO).is_empty(),
            "no environment yet reads as none"
        );
    }

    #[test]
    fn a_tab_keeps_its_number_through_a_tag() {
        let tab = TabId::new(17);
        assert_eq!(TabId::from_tag(tab.tag()), Some(tab));
        assert_eq!(TabId::from_tag(-1), None);
    }
}
