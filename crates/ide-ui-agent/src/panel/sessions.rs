//! The panel's one list of the folder's sessions, bookmarked ones first, else newest first: those of AI tabs and those
//! of the CLIs alike, the open ones with a green circle. A click opens one; the context menu renames, bookmarks, hands
//! over and archives a session and shows the archive.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;
use std::rc::{Rc, Weak};
use std::time::SystemTime;

use ide_thread::{Filter, IndexEntry, ThreadId, ThreadIndex};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSControlTextEditingDelegate, NSMenu, NSMenuDelegate, NSOutlineView, NSTableColumn, NSTableViewStyle, NSView,
};
use objc2_foundation::NSObjectProtocol;
use splat_i18n::t;

use super::rows::{self, Look};
use super::{AgentPanel, PanelOwner};
use crate::AgentKey;
use crate::Resume;
use ide_ui_common::paint;
use ide_ui_common::panel::{Fold, KeyedTree, TreeOwner, tree_rows};
use ide_ui_common::source::OutlineSource;
use ide_ui_common::util::{guarded, item, ns, set_action, set_target};
#[cfg(feature = "selftest")]
mod selftest_probe;

/// Where a row begins: its content, set in by the row's own inset, then starts where the panel's title does.
const ROW_LEADING: f64 = -2.0;
/// Where a row ends, from the list's far edge: its age then ends with the title's button.
const ROW_TRAILING: f64 = 2.0;

#[derive(Clone)]
pub(crate) enum Node {
    /// A session of an AI tab: from the index, or open in a tab and not saved yet.
    Thread {
        entry: IndexEntry,
        tab: Option<AgentKey>,
        bookmarked: bool,
    },
    /// A session the CLI saved from a terminal, which the index does not know.
    Past { resume: Resume, when: SystemTime },
}

impl Node {
    fn open(&self) -> bool {
        match self {
            Node::Thread { tab, .. } => tab.is_some(),
            Node::Past { .. } => false,
        }
    }
}

/// The rows by id, in their order.
#[derive(Default)]
pub(crate) struct Model {
    nodes: HashMap<String, Node>,
    order: Vec<String>,
}

/// An AI tab of the panel's window, as the list shows its session.
pub(crate) trait OpenTab {
    fn key(&self) -> AgentKey;
    fn thread(&self) -> &ThreadId;
    fn title(&self) -> String;
    /// The id of the agent's session.
    fn session(&self) -> Option<String>;
    /// What the index would hold of the thread now.
    fn entry(&self) -> IndexEntry;
}

pub(crate) struct Inputs<'a> {
    pub(crate) index: &'a ThreadIndex,
    pub(crate) root: &'a Path,
    pub(crate) tabs: &'a [&'a dyn OpenTab],
    pub(crate) archived: bool,
    pub(crate) terminal: Vec<ide_session::history::PastSession>,
    /// The Codex threads of the folder begun outside the app, as `thread/list` named them.
    pub(crate) codex: Vec<(Resume, SystemTime)>,
    pub(crate) bookmarks: &'a BTreeSet<String>,
}

impl Model {
    pub(crate) fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    pub(crate) fn build(inputs: &Inputs<'_>) -> Model {
        let mut rows: Vec<(bool, SystemTime, String, Node)> = Vec::new();
        let filter = Filter {
            archived: inputs.archived,
            ..Filter::default()
        };
        let listed = inputs.index.list(&filter);
        let tab_of = |id: &ThreadId| inputs.tabs.iter().copied().find(|t| t.thread() == id);
        // The server lists a session it started under an id of its own, not the one of the tab that joined it.
        let joined = |entry: &IndexEntry| {
            let session = entry.session.as_deref();
            let shows = |tab: &&dyn OpenTab| session.is_some() && tab.session().as_deref() == session;
            tab_of(&entry.id).is_none() && inputs.tabs.iter().any(shows)
        };
        // Without the CLI's session nothing of a thread can be shown again once its tab is closed.
        let entries: Vec<&IndexEntry> = ide_session::history::without_mislabelled(
            (listed.iter().copied())
                .filter(|e| e.cwd.as_deref() == Some(inputs.root))
                .filter(|e| e.session.is_some() || tab_of(&e.id).is_some())
                .filter(|e| !joined(e))
                .collect(),
        );
        for entry in &entries {
            let node = thread_node((*entry).clone(), tab_of(&entry.id), inputs.bookmarks);
            rows.push((
                bookmarked(&node),
                entry.last_activity,
                format!("thread:{}", entry.id),
                node,
            ));
        }
        if !inputs.archived {
            let shown: HashSet<&str> = entries.iter().map(|e| e.id.as_str()).collect();
            for tab in inputs
                .tabs
                .iter()
                .copied()
                .filter(|t| !shown.contains(t.thread().as_str()))
            {
                let mut entry = tab.entry();
                // An archived session stays listed while its tab is open, dimmed, so the menu brings it back.
                entry.archived = inputs.index.get(tab.thread()).is_some_and(|known| known.archived);
                let node = thread_node(entry, Some(tab), inputs.bookmarks);
                rows.push((
                    bookmarked(&node),
                    SystemTime::now(),
                    format!("thread:{}", tab.thread()),
                    node,
                ));
            }
            // A session an AI tab continues shows once, as that tab's.
            let open: Vec<String> = inputs.tabs.iter().filter_map(|t| t.session()).collect();
            let known: HashSet<&str> = listed
                .iter()
                .filter_map(|e| e.session.as_deref())
                .chain(open.iter().map(String::as_str))
                .collect();
            for session in inputs
                .terminal
                .iter()
                .filter(|s| !known.contains(s.id.as_str()))
                .take(30)
            {
                let resume = Resume {
                    session: session.id.clone(),
                    thread: None,
                    title: session.heading(),
                    transcript: Some(session.path.clone()),
                    agent: None,
                };
                let node = Node::Past {
                    resume,
                    when: session.modified,
                };
                rows.push((false, session.modified, format!("past:{}", session.id), node));
            }
            for (resume, when) in inputs
                .codex
                .iter()
                .filter(|(r, _)| !known.contains(r.session.as_str()))
                .take(30)
            {
                let id = format!("past:{}", resume.session);
                let node = Node::Past {
                    resume: resume.clone(),
                    when: *when,
                };
                rows.push((false, *when, id, node));
            }
        }
        rows.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)));
        let mut model = Model::default();
        for (_, _, id, node) in rows {
            model.order.push(id.clone());
            model.nodes.insert(id, node);
        }
        model
    }
}

fn bookmarked(node: &Node) -> bool {
    matches!(node, Node::Thread { bookmarked: true, .. })
}

fn thread_node(entry: IndexEntry, tab: Option<&dyn OpenTab>, bookmarks: &BTreeSet<String>) -> Node {
    let mut entry = entry;
    if let Some(tab) = tab {
        entry.title = tab.title();
    }
    Node::Thread {
        bookmarked: bookmarks.contains(entry.id.as_str()),
        tab: tab.map(OpenTab::key),
        entry,
    }
}

pub(crate) struct SourceIvars {
    panel: Cell<usize>,
    owner: OnceCell<Weak<dyn PanelOwner>>,
    model: RefCell<Model>,
    tree: KeyedTree<String>,
    /// The id of the row the context menu was opened on.
    clicked: RefCell<Option<String>>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements and `Source` does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IDEAgentPanelSource"]
    #[ivars = SourceIvars]
    pub(crate) struct Source;

    unsafe impl NSObjectProtocol for Source {}

    unsafe impl NSControlTextEditingDelegate for Source {}

    unsafe impl NSMenuDelegate for Source {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            guarded((), || self.fill_menu(menu));
        }
    }

    impl Source {
        #[unsafe(method(ideAgentPanelOpen:))]
        fn open(&self, sender: Option<&AnyObject>) {
            guarded((), || {
                let Some(view) = sender.and_then(|s| s.downcast_ref::<NSOutlineView>()) else { return };
                if let Some(id) = KeyedTree::<String>::key_at(view, view.clickedRow())
                    && let Some(owner) = self.owner()
                {
                    self.open_id(owner, &id);
                }
            });
        }

        #[unsafe(method(ideAgentPanelArchive:))]
        fn toggle_archive(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let Some(owner) = self.owner() {
                    owner.toggle_archive(self.ivars().panel.get());
                }
            });
        }

        #[unsafe(method(ideAgentPanelRename:))]
        fn rename(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.rename_clicked());
        }

        #[unsafe(method(ideAgentPanelArchiveItem:))]
        fn archive_item(&self, _sender: Option<&AnyObject>) {
            guarded((), || self.archive_clicked());
        }

        #[unsafe(method(ideAgentPanelBookmark:))]
        fn bookmark(&self, _sender: Option<&AnyObject>) {
            guarded((), || {
                if let (Some(thread), Some(owner)) = (self.clicked_thread(), self.owner()) {
                    let id = ThreadId::from(thread.as_str());
                    let marked = Rc::clone(&owner).is_bookmarked(&id);
                    owner.set_bookmarked(&id, !marked);
                }
            });
        }
    }
);

/// What the row of a node shows, its age as of when the session was last used.
struct Shown<'a> {
    open: bool,
    title: &'a str,
    dim: bool,
    when: SystemTime,
    bookmarked: bool,
}

fn shown(node: &Node) -> Shown<'_> {
    match node {
        Node::Thread { entry, bookmarked, .. } => Shown {
            open: node.open(),
            title: if entry.title.is_empty() {
                t("Neue Sitzung")
            } else {
                entry.title.as_str()
            },
            dim: entry.archived,
            when: entry.last_activity,
            bookmarked: *bookmarked,
        },
        Node::Past { resume, when } => Shown {
            open: false,
            title: resume.title.as_deref().unwrap_or(&resume.session),
            dim: false,
            when: *when,
            bookmarked: false,
        },
    }
}

/// The whole minutes since `when`, finer than any age `short_age` tells apart, so a row's age is formatted only when
/// that changes.
fn minutes_ago(when: SystemTime) -> u64 {
    SystemTime::now().duration_since(when).unwrap_or_default().as_secs() / 60
}

pub(crate) fn outline(mtm: MainThreadMarker) -> (Retained<NSOutlineView>, Retained<Source>) {
    let ivars = SourceIvars {
        panel: Cell::new(0),
        owner: OnceCell::new(),
        model: RefCell::new(Model::default()),
        tree: KeyedTree::default(),
        clicked: RefCell::new(None),
    };
    // SAFETY: NSObject's initializer, called once on the newly allocated object.
    let source: Retained<Source> = unsafe { msg_send![super(Source::alloc(mtm).set_ivars(ivars)), init] };
    let view: Retained<NSOutlineView> = Retained::into_super(ide_ui_common::file_outline::FileOutline::with_insets(
        mtm,
        objc2_foundation::NSRect::ZERO,
        ROW_LEADING,
        Some(ROW_TRAILING),
    ));
    let column = NSTableColumn::initWithIdentifier(NSTableColumn::alloc(mtm), &ns("row"));
    view.addTableColumn(&column);
    // SAFETY: The column was just added to this outline view, which keeps it.
    unsafe { view.setOutlineTableColumn(Some(&column)) };
    view.setHeaderView(None);
    view.setStyle(NSTableViewStyle::SourceList);
    ide_ui_common::ui_size::follow_rows(&view, 22.0);
    view.setColumnAutoresizingStyle(
        objc2_app_kit::NSTableViewColumnAutoresizingStyle::FirstColumnOnlyAutoresizingStyle,
    );
    OutlineSource::attach(&view, &*source, tree_rows());
    set_action(&view, &source, sel!(ideAgentPanelOpen:));
    ide_ui_common::util::context_menu(mtm, &view, &*source);
    (view, source)
}

impl TreeOwner for Source {
    type Key = String;

    fn tree(&self) -> &KeyedTree<String> {
        &self.ivars().tree
    }

    fn with_children<R>(&self, parent: Option<&String>, read: impl FnOnce(&[String]) -> R) -> R {
        match parent {
            None => read(&self.ivars().model.borrow().order),
            Some(_) => read(&[]),
        }
    }

    fn cell(&self, id: &String) -> Option<Retained<NSView>> {
        let model = self.ivars().model.borrow();
        let shown = shown(model.nodes.get(id)?);
        let look = (
            shown.open,
            shown.title,
            shown.dim,
            minutes_ago(shown.when),
            shown.bookmarked,
        );
        self.ivars().tree.cell(id, &look, || Some(self.build_cell(&shown)))
    }

    fn fold(&self, _id: &String, _place: usize) -> Fold {
        Fold::Leaf
    }

    fn user_toggled(&self, _id: String, _open: bool) {}
}

impl Source {
    /// Tells the list the id of its panel and who does what the user chooses, once.
    pub(crate) fn set_panel(&self, key: usize, owner: Weak<dyn PanelOwner>) {
        self.ivars().panel.set(key);
        self.ivars().owner.get_or_init(|| owner);
    }

    fn owner(&self) -> Option<Rc<dyn PanelOwner>> {
        self.ivars().owner.get()?.upgrade()
    }

    pub(crate) fn show(&self, view: &NSOutlineView, model: Model) {
        *self.ivars().model.borrow_mut() = model;
        self.ivars().tree.reload(view);
        let model = self.ivars().model.borrow();
        self.ivars().tree.keep(|id| model.nodes.contains_key(id));
        drop(model);
        view.sizeLastColumnToFit();
    }

    /// The row of what `shown` holds: whether it is open, its title and how long ago it was used.
    fn build_cell(&self, shown: &Shown<'_>) -> Retained<NSView> {
        rows::cell(
            self.mtm(),
            &Look {
                open: shown.open,
                title: shown.title,
                dim: shown.dim,
                detail: &crate::short_age(shown.when),
                badge: shown.bookmarked.then(|| ("bookmark.fill", paint::accent())),
            },
        )
    }

    /// Opens the session of the row `id`, or selects its open tab.
    fn open_id(&self, owner: Rc<dyn PanelOwner>, id: &str) {
        let node = self.ivars().model.borrow().nodes.get(id).cloned();
        if let Some(node) = node {
            owner.open_row(self.ivars().panel.get(), node);
        }
    }

    fn clicked_thread(&self) -> Option<String> {
        self.ivars()
            .clicked
            .borrow()
            .as_deref()
            .and_then(|id| id.strip_prefix("thread:"))
            .map(str::to_string)
    }

    /// Fills `menu` as the context menu of the row clicked last.
    fn fill_menu(&self, menu: &NSMenu) {
        let found = self.owner().and_then(|owner| {
            let panel = owner.panel(self.ivars().panel.get())?;
            Some((owner, panel))
        });
        let Some((owner, panel)) = found else {
            menu.removeAllItems();
            return;
        };
        let row = panel.sessions.clickedRow();
        self.fill_menu_for(&owner, menu, &panel, row);
    }

    /// The context menu of row `row` of the list, `-1` for none, with the bookmarks `owner` knows.
    fn fill_menu_for(&self, owner: &Rc<dyn PanelOwner>, menu: &NSMenu, panel: &AgentPanel, row: isize) {
        menu.removeAllItems();
        menu.setAutoenablesItems(false);
        let id = KeyedTree::key_at(&panel.sessions, row);
        *self.ivars().clicked.borrow_mut() = id;
        let mtm = self.mtm();
        let add = |title: &str, action: objc2::runtime::Sel| {
            let entry = item(mtm, title, Some(action), "");
            set_target(&entry, self);
            menu.addItem(&entry);
        };
        if let Some(thread) = self.clicked_thread() {
            let archived = matches!(
                self.ivars().model.borrow().nodes.get(&format!("thread:{thread}")),
                Some(Node::Thread { entry, .. }) if entry.archived
            );
            add(t("Umbenennen …"), sel!(ideAgentPanelRename:));
            let marked = Rc::clone(owner).is_bookmarked(&ThreadId::from(thread.as_str()));
            add(
                if marked {
                    t("Lesezeichen entfernen")
                } else {
                    t("Lesezeichen setzen")
                },
                sel!(ideAgentPanelBookmark:),
            );
            if let Some(entry) = owner.hand_over_item(panel.id, &ThreadId::from(thread.as_str())) {
                menu.addItem(&entry);
            }
            add(
                if archived {
                    t("Aus dem Archiv holen")
                } else {
                    t("Archivieren")
                },
                sel!(ideAgentPanelArchiveItem:),
            );
            menu.addItem(&objc2_app_kit::NSMenuItem::separatorItem(mtm));
        }
        add(
            if panel.shows_archive() {
                t("Zurück zu den Sitzungen")
            } else {
                t("Archiv zeigen")
            },
            sel!(ideAgentPanelArchive:),
        );
    }

    /// Asks for a new name of the session clicked last and gives it that.
    fn rename_clicked(&self) {
        if let (Some(thread), Some(owner)) = (self.clicked_thread(), self.owner()) {
            let listed = self.listed(&thread).map(|entry| entry.title);
            let id = ThreadId::from(thread.as_str());
            owner.rename(self.mtm(), self.ivars().panel.get(), &id, listed.as_deref());
        }
    }

    fn archive_clicked(&self) {
        if let (Some(thread), Some(owner)) = (self.clicked_thread(), self.owner()) {
            let archived = self.listed(&thread).is_some_and(|e| e.archived);
            owner.set_archived(&ThreadId::from(thread.as_str()), !archived);
        }
    }

    /// The index's entry of the listed thread `thread`, as the list was read last.
    fn listed(&self, thread: &str) -> Option<ide_thread::IndexEntry> {
        match self.ivars().model.borrow().nodes.get(&format!("thread:{thread}")) {
            Some(Node::Thread { entry, .. }) => Some(entry.clone()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::{Duration, UNIX_EPOCH};

    use ide_core::testing::Scratch;
    use ide_session::history::PastSession;
    use ide_thread::{IndexEntry, Status, ThreadId, ThreadIndex};

    use super::*;

    fn at(seconds: u64) -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(seconds)
    }

    fn entry(id: &str, cwd: &Path, when: u64, session: Option<&str>) -> IndexEntry {
        IndexEntry {
            id: ThreadId::from(id),
            title: id.to_string(),
            agent: "claude".into(),
            group: None,
            archived: false,
            last_activity: at(when),
            status: Status::default(),
            session: session.map(str::to_string),
            cwd: Some(cwd.to_path_buf()),
            cost_usd: None,
        }
    }

    fn past(id: &str, when: u64) -> PastSession {
        PastSession {
            id: id.into(),
            title: Some(format!("title {id}")),
            first_prompt: None,
            last_prompt: None,
            git_branch: None,
            modified: at(when),
            path: PathBuf::from(format!("/t/{id}.jsonl")),
        }
    }

    fn build(index: &ThreadIndex, root: &Path, archived: bool, terminal: Vec<PastSession>, marks: &[&str]) -> Model {
        let bookmarks = marks.iter().map(|m| m.to_string()).collect();
        Model::build(&Inputs {
            index,
            root,
            tabs: &[],
            archived,
            terminal,
            codex: Vec::new(),
            bookmarks: &bookmarks,
        })
    }

    #[test]
    fn bookmarked_sessions_come_first_then_the_newest() {
        let scratch = Scratch::new("sessions-order");
        let root = Path::new("/project");
        let mut index = ThreadIndex::open(scratch.path());
        for (id, when) in [("old", 1), ("new", 3), ("marked", 2)] {
            index.upsert(entry(id, root, when, Some(id))).unwrap();
        }
        let model = build(&index, root, false, vec![past("cli", 4)], &["marked"]);
        assert_eq!(model.order, ["thread:marked", "past:cli", "thread:new", "thread:old"]);
    }

    #[test]
    fn only_sessions_of_the_folder_are_listed() {
        let scratch = Scratch::new("sessions-folder");
        let mut index = ThreadIndex::open(scratch.path());
        index
            .upsert(entry("here", Path::new("/project"), 1, Some("s1")))
            .unwrap();
        index
            .upsert(entry("elsewhere", Path::new("/other"), 2, Some("s2")))
            .unwrap();
        let model = build(&index, Path::new("/project"), false, Vec::new(), &[]);
        assert_eq!(model.order, ["thread:here"]);
    }

    #[test]
    fn a_terminal_session_the_index_knows_shows_once() {
        let scratch = Scratch::new("sessions-known");
        let root = Path::new("/project");
        let mut index = ThreadIndex::open(scratch.path());
        index.upsert(entry("tab", root, 1, Some("s1"))).unwrap();
        let model = build(&index, root, false, vec![past("s1", 5), past("s2", 6)], &[]);
        assert_eq!(model.order, ["past:s2", "thread:tab"]);
    }

    struct Joined(AgentKey, ThreadId);

    impl OpenTab for Joined {
        fn key(&self) -> AgentKey {
            self.0
        }

        fn thread(&self) -> &ThreadId {
            &self.1
        }

        fn title(&self) -> String {
            "open".into()
        }

        fn session(&self) -> Option<String> {
            Some("s1".into())
        }

        fn entry(&self) -> IndexEntry {
            entry("here", Path::new("/project"), 3, Some("s1"))
        }
    }

    #[test]
    fn a_session_the_server_started_shows_once_while_a_tab_has_it_open() {
        let scratch = Scratch::new("sessions-joined");
        let root = Path::new("/project");
        let mut index = ThreadIndex::open(scratch.path());
        index.upsert(entry("there", root, 1, Some("s1"))).unwrap();
        index.upsert(entry("other", root, 2, Some("s2"))).unwrap();
        let tab = Joined(AgentKey::new(1), ThreadId::from("here"));
        let model = Model::build(&Inputs {
            index: &index,
            root,
            tabs: &[&tab],
            archived: false,
            terminal: Vec::new(),
            codex: Vec::new(),
            bookmarks: &BTreeSet::new(),
        });
        assert_eq!(model.order, ["thread:here", "thread:other"]);
        let closed = build(&index, root, false, Vec::new(), &[]);
        assert_eq!(closed.order, ["thread:other", "thread:there"]);
    }

    #[test]
    fn a_thread_the_cli_never_answered_is_not_listed_without_its_tab() {
        let scratch = Scratch::new("sessions-unstarted");
        let root = Path::new("/project");
        let mut index = ThreadIndex::open(scratch.path());
        index.upsert(entry("started", root, 1, Some("s1"))).unwrap();
        index.upsert(entry("unstarted", root, 2, None)).unwrap();
        let model = build(&index, root, false, Vec::new(), &[]);
        assert_eq!(model.order, ["thread:started"]);
    }

    #[test]
    fn the_archive_lists_no_terminal_sessions() {
        let scratch = Scratch::new("sessions-archive");
        let root = Path::new("/project");
        let mut index = ThreadIndex::open(scratch.path());
        let mut gone = entry("gone", root, 1, Some("s1"));
        gone.archived = true;
        index.upsert(gone).unwrap();
        index.upsert(entry("kept", root, 2, Some("s2"))).unwrap();
        let model = build(&index, root, true, vec![past("cli", 3)], &[]);
        assert_eq!(model.order, ["thread:gone"]);
    }

    #[test]
    fn at_most_thirty_terminal_sessions_are_listed() {
        let scratch = Scratch::new("sessions-many");
        let index = ThreadIndex::open(scratch.path());
        let terminal = (0..40).map(|n| past(&format!("s{n}"), n)).collect();
        let model = build(&index, Path::new("/project"), false, terminal, &[]);
        assert_eq!(model.order.len(), 30);
    }
}
