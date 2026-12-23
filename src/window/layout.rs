//! Saving a folder's window tabs, their panes and their documents, and opening them again when the folder opens (E24,
//! E60, E145).
//!
//! Documents come back by opening what they showed: files, a new shell in the terminal's last folder, a page, an AI
//! session; a CLI thread of an older version comes back as a terminal. Terminals and AI sessions run what the folder
//! configures, so they come back only in a trusted folder (E22); a document whose file is gone stays away, and a tab
//! left without documents with it. Editors open through the caller, so a launch can put the copies a crash left in
//! their places (`session::restore`).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::Path;
use std::rc::Rc;

use ide_layout::{Editor, Layout, Node, Tab, Untitled, Welcome, WindowTab};
use ide_ui_common::disk;
use ide_window_model::record::joined;
use ide_window_model::waiting;

use objc2::DefinedClass;
use objc2_foundation::NSRect;

use super::tabs::TabWindow;
use super::{Panel, TabId, TabKind, WindowController};

mod editors;
mod later;
mod meanwhile;

pub(crate) use meanwhile::{Meanwhile, Opened};

/// What comes back of a window's layout after its first frame: the tabs that wait and the files that load late.
#[derive(Default)]
pub(super) struct State {
    waiting: waiting::Waiting<TabId, NSRect>,
    editors: editors::Editors,
    /// What the last run's window showed, until its folder is read and its tabs come back.
    expected: RefCell<Option<crate::session::WindowRecord>>,
}

/// The restore of a window's layout with the state it owns.
pub(crate) struct Restoring<'a> {
    controller: &'a WindowController,
    state: &'a State,
}

impl WindowController {
    pub(crate) fn restoring(&self) -> Restoring<'_> {
        Restoring {
            controller: self,
            state: &self.ivars().layout,
        }
    }
}

/// A document an editor of a layout shows.
pub(crate) enum Document<'a> {
    File(&'a Path),
    /// An untitled one, by the name of its copy.
    Untitled(&'a str),
}

/// Opens a document's editor where the window's open target says; whether it did.
pub(crate) type Opener<'a> = dyn FnMut(&WindowController, Document) -> bool + 'a;

/// Saves the window tabs of `controller`'s window for its folder; a window without a folder keeps nothing.
pub(crate) fn save(controller: &WindowController) {
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    if !controller.ivars().closing.keeps_layout() || controller.context().session().is_quitting() {
        return;
    }
    let (waiting, opened) = controller.restoring().state.waiting.tabs();
    let reopen = |document: &super::tabs::Document| {
        reopenable(controller, document.id, document.kind, document.key().as_deref())
    };
    let shown = (controller.tabs().ordered().iter())
        .map(|tab| waiting::Shown {
            documents: super::documents::ids_of(&tab.documents()),
            root: tab.panes.layout(&reopen),
        })
        .collect();
    let layout = waiting::merged(shown, waiting, &opened, controller.tabs().selected());
    controller
        .context()
        .session()
        .write_soon("saving the window tabs", move || ide_layout::save(&root, &layout));
}

/// How the document `id` opens again, if it can.
fn reopenable(controller: &WindowController, id: TabId, kind: TabKind, key: Option<&str>) -> Option<Tab> {
    match kind {
        TabKind::Editor => match key {
            Some(path) => Tab::new(&Editor { path: path.into() }),
            None => crate::editor::tab_document(controller, id).and_then(|(_, recovery)| {
                Tab::new(&Untitled {
                    recovery: recovery.as_str().to_string(),
                })
            }),
        },
        TabKind::Welcome => Tab::new(&Welcome {}),
        TabKind::Terminal => crate::terminal::folder_of_tab(controller, id).and_then(|folder| {
            Tab::new(&crate::terminal::KeptTerminal {
                folder,
                server: crate::terminal::server_terminal_of_tab(controller, id),
            })
        }),
        TabKind::Browser => {
            crate::browser::url_of_tab(controller, id).and_then(|url| {
                match crate::site_preview::page_of(controller.context(), &url) {
                    Some(path) => Tab::new(&crate::site_preview::KeptSite { path }),
                    None => Tab::new(&crate::browser::KeptPage { url }),
                }
            })
        }
        TabKind::Agent => {
            let key = key?;
            ide_ui_agent::of_workspace(controller)
                .into_iter()
                .find(|tab| tab.tab_key() == key)
                .and_then(|tab| tab.session_id())
                .and_then(|session| Tab::new(&crate::agent_tab::KeptAgent(ide_ui_agent::KeptSession { session })))
        }
        TabKind::Console => crate::debug::console_of_tab(controller, id)
            .and_then(|(title, history)| Tab::new(&crate::debug::KeptConsole { title, history })),
        TabKind::Leitstand => Tab::new(&ide_ui_factory::KeptLeitstand {}),
        TabKind::Order => {
            let key = key?;
            match ide_ui_factory::draft_of_tab_key(key) {
                Some(draft) => Tab::new(&ide_ui_factory::KeptDraft {
                    draft: draft.to_string(),
                }),
                None => ide_ui_factory::order_of_tab_key(key).and_then(|order| {
                    Tab::new(&ide_ui_factory::KeptOrder {
                        order: order.to_string(),
                    })
                }),
            }
        }
        TabKind::Preview => key.and_then(crate::preview::kept),
        TabKind::Diff | TabKind::Log | TabKind::Plan | TabKind::File => None,
    }
}

/// Opens the window tabs saved for `controller`'s folder, each editor's document through `editor`; the welcome page
/// the window started with gives way once anything opened, unless the layout has one. Only the tab in front, a split
/// layout's tabs and those `now` asks for open at once; the others follow one per frame (`later`).
pub(crate) fn restore(controller: &WindowController, editor: &mut Opener, now: &dyn Fn(&WindowTab) -> bool) {
    controller.restoring().cancel();
    let Some(root) = controller.folder().project_root() else {
        return;
    };
    let Some(layout) = ide_layout::load(&root).filter(|layout| layout.document_count() > 0) else {
        return;
    };
    let welcome = controller
        .tabs()
        .documents()
        .into_iter()
        .find(|document| document.kind == TabKind::Welcome)
        .map(|document| document.id);
    // A remote workspace's terminals and agents run on its machine, so they come back without trust here (E209).
    let opener = Documents {
        root: &root,
        trusted: controller.folder().is_trusted() || crate::window::remote_of(controller).is_some(),
        editor: RefCell::new(editor),
    };
    controller.restoring().keep_place();
    let (firsts, opened, waiting) = restore_front(controller, &opener, &layout, now);
    if let Some(id) = layout.selected.and_then(|index| firsts.get(index).copied().flatten()) {
        controller.tabs().select(id);
    }
    let lost_front = (layout.selected)
        .filter(|index| firsts.get(*index).copied().flatten().is_none())
        .and_then(|index| layout.tabs.get(index)?.documents().into_iter().find_map(Tab::read))
        .map(|crate::agent_tab::KeptAgent(kept)| kept.session);
    controller.restoring().state.waiting.set_lost_front(lost_front);
    if let Some(welcome) = welcome
        && controller.tabs().documents().len() > 1
        && !layout
            .tabs
            .iter()
            .flat_map(WindowTab::documents)
            .any(Tab::is::<Welcome>)
    {
        controller.tabs().close(welcome);
    }
    controller.tabs().settle_restored();
    controller.restoring().hold_place();
    if waiting.is_empty() {
        later::opened_at_once(controller);
    } else {
        let later = waiting::Later {
            opening: waiting::Opening {
                root: root.clone(),
                trusted: opener.trusted,
                font_size: ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE),
            },
            tabs: waiting,
            opened,
        };
        later::wait(controller, later);
    }
}

/// The tabs of a layout opened at once and those that wait.
type Front = (
    Vec<Option<TabId>>,
    Vec<(usize, Vec<TabId>)>,
    VecDeque<(usize, WindowTab)>,
);

/// Opens the tab in front of `layout` and the others that open at once; each tab's document in front, the documents
/// each opened tab started with and the tabs that wait, all by their index in the layout. When none of them kept a
/// document, the others open at once too.
fn restore_front(
    controller: &WindowController,
    opener: &Documents,
    layout: &Layout,
    now: &dyn Fn(&WindowTab) -> bool,
) -> Front {
    let front = layout.selected.unwrap_or(0);
    let split = layout.tabs.iter().any(|tab| matches!(tab.root, Node::Split { .. }));
    let mut firsts = vec![None; layout.tabs.len()];
    let mut opened = Vec::new();
    let mut waiting = VecDeque::new();
    let mut open = |index: usize, window_tab: &WindowTab, opened: &mut waiting::Started<TabId>| {
        let tab = match controller.tabs().current() {
            Some(current) if current.is_empty() && current.panes.all().len() == 1 => current,
            _ => controller.tabs().new_after_front(),
        };
        firsts[index] = restore_tab(controller, opener, window_tab, &tab);
        if firsts[index].is_some() {
            opened.push((index, super::documents::ids_of(&tab.documents())));
        }
    };
    for (index, window_tab) in layout.tabs.iter().enumerate() {
        if split || index == front || now(window_tab) {
            open(index, window_tab, &mut opened);
        } else {
            waiting.push_back((index, window_tab.clone()));
        }
    }
    if opened.is_empty() {
        for (index, window_tab) in waiting.drain(..) {
            open(index, &window_tab, &mut opened);
        }
    }
    (firsts, opened, waiting)
}

/// Fills `tab` with the panes of the window tab `window_tab`, closing it if none of its documents opened; the document
/// in front of its active pane, if any opened.
fn restore_tab(
    controller: &WindowController,
    opener: &Documents,
    window_tab: &WindowTab,
    tab: &Rc<TabWindow>,
) -> Option<TabId> {
    for (pane, saved) in tab.panes.build(&window_tab.root) {
        let mut front = None;
        for (index, document) in saved.documents.iter().enumerate() {
            let before = tab.panes.count(pane);
            controller.tabs().open_into(tab, pane, || {
                opener.open(controller, document);
            });
            if index == saved.selected && tab.panes.count(pane) > before {
                front = tab.panes.front(pane).map(|doc| doc.id);
            }
        }
        if let Some(front) = front {
            tab.panes.select(front);
        }
    }
    tab.panes.prune();
    if tab.is_empty() {
        controller.workspace().loosen();
        tab.window().close();
        return None;
    }
    tab.refresh();
    let first = tab.focused().map(|doc| doc.id);
    // A Markdown preview is not saved, as it opens with its editor when nothing else is beside it.
    if tab.documents().len() == 1
        && let Some(id) = first
    {
        controller.restoring().allow_restored_preview(id);
        if let Some(view) = crate::editor::editor_of_tab(controller, id) {
            crate::markdown::opened(&view);
        }
    }
    first
}

/// How the documents of a layout open.
struct Documents<'a, 'b> {
    root: &'a Path,
    trusted: bool,
    editor: RefCell<&'a mut Opener<'b>>,
}

impl Documents<'_, '_> {
    /// Opens `tab`; whether it opened. A kind no feature of this version reads opens nothing.
    fn open(&self, controller: &WindowController, tab: &Tab) -> bool {
        let (root, trusted) = (self.root, self.trusted);
        if tab.is::<Welcome>() {
            super::welcome::open(controller);
            return true;
        }
        if let Some(Editor { path }) = tab.read() {
            return (self.editor.borrow_mut())(controller, Document::File(&path));
        }
        if let Some(Untitled { recovery }) = tab.read() {
            return (self.editor.borrow_mut())(controller, Document::Untitled(&recovery));
        }
        if let Some(crate::browser::KeptPage { url }) = tab.read() {
            crate::browser::open_tab(controller, Some(&url));
            return true;
        }
        if let Some(opened) = crate::preview::reopen(controller, tab) {
            return opened;
        }
        // The Leitstand's tabs only show what the factory knows; orders come back paused on their own (E167).
        if tab.is::<ide_ui_factory::KeptLeitstand>() {
            controller.folder().attach_panel(Panel::Leitstand);
            return crate::leitstand_ui::reopen_leitstand(controller);
        }
        if let Some(ide_ui_factory::KeptOrder { order }) = tab.read() {
            controller.folder().attach_panel(Panel::Leitstand);
            return crate::leitstand_ui::reopen_order(controller, &order);
        }
        if let Some(ide_ui_factory::KeptDraft { draft }) = tab.read() {
            controller.folder().attach_panel(Panel::Leitstand);
            return crate::leitstand_ui::reopen_draft(controller, &draft);
        }
        // Only the history comes back; no session starts or attaches (Review C18).
        if let Some(crate::debug::KeptConsole { title, history }) = tab.read() {
            controller.folder().attach_panel(Panel::Debug);
            return crate::debug::reopen_console(controller, &title, history);
        }
        trusted && self.open_trusted(controller, root, tab)
    }

    /// Opens `tab` of a kind that runs what the folder configures; whether it opened.
    fn open_trusted(&self, controller: &WindowController, root: &Path, tab: &Tab) -> bool {
        if let Some(crate::terminal::KeptTerminal { folder, server }) = tab.read() {
            crate::terminal::reopen_tab(
                controller,
                Some(folder.as_path()).filter(|f| !disk::folder_gone(f)),
                server,
            );
            return true;
        }
        if let Some(crate::site_preview::KeptSite { path }) = tab.read()
            && !disk::file_gone(&path)
        {
            crate::site_preview::open(controller, &path);
            return true;
        }
        if let Some(crate::agent_tab::KeptAgent(ide_ui_agent::KeptSession { session })) = tab.read() {
            return resume_agent(controller, root, &session);
        }
        if tab.read::<crate::terminal::KeptCli>().is_some() {
            crate::terminal::open_tab(controller, Some(root));
            return true;
        }
        false
    }
}

/// Opens the AI tab of the session `session` again with the agent that ran it, which resumes it once the tab is in
/// front or gets a prompt; a self-test plays a recording instead, since it runs no agent.
fn resume_agent(controller: &WindowController, root: &Path, session: &str) -> bool {
    #[cfg(feature = "selftest")]
    if std::env::var_os("IDE_SELFTEST").is_some_and(|name| name != "server-detach") {
        return crate::selftest::replay_agent(controller, session);
    }
    let open = ide_ui_agent::of_workspace(controller)
        .iter()
        .any(|tab| tab.session_id().as_deref() == Some(session));
    open || (controller.folder().past_session(session))
        .or_else(|| ide_ui_agent::past_session_in_time(root, session))
        .is_some_and(|(agent, resume)| ide_ui_agent::restore_agent(controller, agent, resume).is_some())
}

impl Restoring<'_> {
    /// Opens the tabs the folder's window had when it closed, as opening a folder does, once the folder is read.
    pub(crate) fn open_layout(&self) {
        let meanwhile = Meanwhile::from_now(self.controller);
        self.controller.folder().when_ready(move |controller| {
            let size = ide_core::settings::Settings::load_user().get(&ide_core::settings::keys::FONT_SIZE);
            meanwhile.put_back(controller, |opened| {
                let mut editor = |controller: &WindowController, document: Document| match document {
                    Document::File(path) => {
                        !opened.shows(controller, path) && controller.restoring().restore_editor(path, size).is_some()
                    }
                    Document::Untitled(_) => false,
                };
                restore(controller, &mut editor, &|_| false);
            });
        });
    }

    /// Keeps what the last run's window showed until its tabs come back, so that a record written before that still
    /// names them; `None` once they do.
    pub(crate) fn expect(&self, record: Option<crate::session::WindowRecord>) {
        self.state.expected.replace(record);
    }
}

/// What the window shows, for the next launch: its folder, its editors and welcome pages in every tab and which
/// one is in front. The tabs of the other documents are the layout's, which `layout::restore` opens again.
pub(crate) fn record(controller: &WindowController) -> crate::session::WindowRecord {
    use crate::session::TabRecord;
    let selected = controller.tabs().selected();
    let mut record = crate::session::WindowRecord {
        project: controller.folder().project(),
        remote: crate::window::remote_of(controller).map(|remote| remote.target()),
        ..Default::default()
    };
    for document in controller.tabs().documents() {
        let tab = match document.kind {
            TabKind::Welcome => TabRecord::Welcome,
            TabKind::Editor => match crate::editor::tab_document(controller, document.id)
                .or_else(|| controller.restoring().restored_editor_record(document.id))
            {
                Some((path, recovery)) => TabRecord::Editor {
                    path,
                    recovery: recovery.as_str().to_string(),
                },
                None => continue,
            },
            _ => continue,
        };
        if selected == Some(document.id) {
            record.selected = Some(record.tabs.len());
        }
        record.tabs.push(tab);
    }
    match controller.restoring().state.expected.borrow().as_ref() {
        Some(expected) => joined(expected, record),
        None => record,
    }
}

#[cfg(test)]
mod tests;
